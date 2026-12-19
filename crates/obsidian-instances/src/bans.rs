use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Duration;

use chrono::Utc;
use obsidian_common::{CommonError, InstanceId, Result};
use serde_json::Value;

use crate::entries::{self, BANNED_IPS, BANNED_PLAYERS};
use crate::manager::InstanceManager;
use crate::model::{BanOptions, IpBan};

const MAX_REASON_CHARS: usize = 200;
const MIN_BAN_SECS: u64 = 60;
const MAX_BAN_SECS: u64 = 10 * 365 * 24 * 60 * 60;
const SWEEP_EVERY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy)]
pub(crate) enum Target {
	Player,
	Ip,
}

impl Target {
	fn as_str(self) -> &'static str {
		match self {
			Self::Player => "player",
			Self::Ip => "ip",
		}
	}
}

pub(crate) struct Prepared {
	pub reason: Option<String>,
	pub expires: Option<i64>,
}

pub(crate) fn prepare(options: BanOptions) -> Result<Prepared> {
	let reason = options.reason.map(|reason| reason.trim().to_owned()).filter(|reason| !reason.is_empty());
	if let Some(reason) = &reason {
		if reason.chars().count() > MAX_REASON_CHARS {
			return Err(CommonError::Invalid(format!("a ban reason can be at most {MAX_REASON_CHARS} characters")));
		}
		if reason.chars().any(char::is_control) {
			return Err(CommonError::Invalid("a ban reason must be a single line of plain text".into()));
		}
	}
	let expires = options
		.duration
		.map(|duration| {
			let seconds = duration.as_secs();
			if !(MIN_BAN_SECS..=MAX_BAN_SECS).contains(&seconds) {
				return Err(CommonError::Invalid("a temporary ban lasts between a minute and ten years".into()));
			}
			Ok(Utc::now().timestamp() + seconds as i64)
		})
		.transpose()?;
	Ok(Prepared { reason, expires })
}

pub(crate) fn parse_ip(ip: &str) -> Result<String> {
	ip.trim()
		.parse::<IpAddr>()
		.map(|ip| ip.to_string())
		.map_err(|_| CommonError::Invalid(format!("'{}' is not an IP address", ip.trim())))
}

impl InstanceManager {
	pub async fn ip_bans(&self, id: InstanceId) -> Result<Vec<IpBan>> {
		let instance = self.get(id).await?;
		if instance.loader.is_bedrock() {
			return Ok(Vec::new());
		}
		let dir = instance.directory;
		let temporary = self.temporary_expiries(id, Target::Ip).await?;
		let now = Utc::now().timestamp();
		let mut bans: Vec<IpBan> = entries::read_entries(&dir, BANNED_IPS)
			.await?
			.iter()
			.filter(|entry| !entries::is_expired(entry, now))
			.filter_map(|entry| {
				let ip = entries::text(entry, "ip")?.to_owned();
				let mut details = entries::details(entry);
				details.expires = details.expires.or_else(|| temporary.get(&ip).copied());
				Some(IpBan { ip, details })
			})
			.collect();
		bans.sort_by(|a, b| a.ip.cmp(&b.ip));
		Ok(bans)
	}

	pub async fn ban_ip(&self, id: InstanceId, ip: &str, options: BanOptions) -> Result<()> {
		let ip = parse_ip(ip)?;
		if self.get(id).await?.loader.is_bedrock() {
			return Err(CommonError::Invalid("Bedrock Dedicated Server has no IP bans".into()));
		}
		let Prepared { reason, expires } = prepare(options)?;
		if self.is_active_instance(id) {
			let command = match &reason {
				Some(reason) => format!("ban-ip {ip} {reason}"),
				None => format!("ban-ip {ip}"),
			};
			self.send_command(id, &command).await?;
		} else {
			let dir = self.get(id).await?.directory;
			let mut entry = entries::ban_fields(reason.as_deref(), expires);
			entry.insert("ip".into(), Value::String(ip.clone()));
			entries::edit_entries(&dir, BANNED_IPS, |list| {
				list.retain(|known| entries::text(known, "ip") != Some(ip.as_str()));
				list.push(Value::Object(entry));
			})
			.await?;
		}
		self.track_ban(id, Target::Ip, &ip, expires).await
	}

	pub async fn pardon_ip(&self, id: InstanceId, ip: &str) -> Result<()> {
		let ip = parse_ip(ip)?;
		if self.is_active_instance(id) {
			self.send_command(id, &format!("pardon-ip {ip}")).await?;
		} else {
			let dir = self.get(id).await?.directory;
			entries::edit_entries(&dir, BANNED_IPS, |list| list.retain(|known| entries::text(known, "ip") != Some(ip.as_str())))
				.await?;
		}
		self.track_ban(id, Target::Ip, &ip, None).await
	}

	pub(crate) async fn track_ban(&self, id: InstanceId, kind: Target, target: &str, expires: Option<i64>) -> Result<()> {
		let target = target.to_ascii_lowercase();
		match expires {
			Some(expires) => {
				sqlx::query(
					"INSERT INTO temporary_bans (instance_id, kind, target, expires_at) VALUES (?, ?, ?, ?) \
					 ON CONFLICT (instance_id, kind, target) DO UPDATE SET expires_at = excluded.expires_at",
				)
				.bind(id)
				.bind(kind.as_str())
				.bind(target)
				.bind(expires)
				.execute(self.db.pool())
				.await?;
			}
			None => {
				sqlx::query("DELETE FROM temporary_bans WHERE instance_id = ? AND kind = ? AND target = ?")
					.bind(id)
					.bind(kind.as_str())
					.bind(target)
					.execute(self.db.pool())
					.await?;
			}
		}
		Ok(())
	}

	pub(crate) async fn temporary_expiries(&self, id: InstanceId, kind: Target) -> Result<HashMap<String, i64>> {
		let rows: Vec<(String, i64)> =
			sqlx::query_as("SELECT target, expires_at FROM temporary_bans WHERE instance_id = ? AND kind = ?")
				.bind(id)
				.bind(kind.as_str())
				.fetch_all(self.db.pool())
				.await?;
		Ok(rows.into_iter().collect())
	}

	pub(crate) async fn lift_expired_bans(&self) -> Result<()> {
		let due: Vec<(i64, InstanceId, String, String)> =
			sqlx::query_as("SELECT id, instance_id, kind, target FROM temporary_bans WHERE expires_at <= ?")
				.bind(Utc::now().timestamp())
				.fetch_all(self.db.pool())
				.await?;
		for (row, instance, kind, target) in due {
			if self.ensure_no_exclusive_operation(instance).is_err() {
				continue;
			}
			let lifted = if kind == Target::Ip.as_str() {
				self.lift_ip_ban(instance, &target).await
			} else {
				self.lift_player_ban(instance, &target).await
			};
			match lifted {
				Ok(()) => {
					sqlx::query("DELETE FROM temporary_bans WHERE id = ?").bind(row).execute(self.db.pool()).await?;
				}
				Err(error) => tracing::warn!(instance, %target, %error, "could not lift an expired ban yet"),
			}
		}
		Ok(())
	}

	async fn lift_player_ban(&self, id: InstanceId, name: &str) -> Result<()> {
		if self.is_active_instance(id) {
			return self.send_command(id, &format!("pardon {name}")).await;
		}
		let dir = self.get(id).await?.directory;
		entries::remove_player(&dir, BANNED_PLAYERS, name).await
	}

	async fn lift_ip_ban(&self, id: InstanceId, ip: &str) -> Result<()> {
		if self.is_active_instance(id) {
			return self.send_command(id, &format!("pardon-ip {ip}")).await;
		}
		let dir = self.get(id).await?.directory;
		entries::edit_entries(&dir, BANNED_IPS, |list| {
			list.retain(|known| !entries::text(known, "ip").is_some_and(|known| known.eq_ignore_ascii_case(ip)));
		})
		.await
	}
}

pub(crate) fn spawn_sweeper(manager: InstanceManager) {
	tokio::spawn(async move {
		let mut interval = tokio::time::interval(SWEEP_EVERY);
		loop {
			interval.tick().await;
			if let Err(error) = manager.lift_expired_bans().await {
				tracing::warn!(%error, "checking for expired bans failed");
			}
		}
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	fn options(reason: Option<&str>, secs: Option<u64>) -> BanOptions {
		BanOptions { reason: reason.map(str::to_owned), duration: secs.map(Duration::from_secs) }
	}

	#[test]
	fn reasons_must_be_one_short_line() {
		assert!(prepare(options(Some("griefing"), None)).is_ok());
		assert!(prepare(options(Some("a\nstop"), None)).is_err());
		assert!(prepare(options(Some(&"x".repeat(MAX_REASON_CHARS + 1)), None)).is_err());
		assert_eq!(prepare(options(Some("   "), None)).unwrap().reason, None);
	}

	#[test]
	fn durations_are_bounded() {
		assert!(prepare(options(None, Some(5))).is_err());
		assert!(prepare(options(None, Some(MAX_BAN_SECS + 1))).is_err());
		let expires = prepare(options(None, Some(3600))).unwrap().expires.unwrap();
		assert!((expires - Utc::now().timestamp() - 3600).abs() <= 2);
		assert_eq!(prepare(options(None, None)).unwrap().expires, None);
	}

	#[test]
	fn ips_are_normalised() {
		assert_eq!(parse_ip(" 10.0.0.1 ").unwrap(), "10.0.0.1");
		assert_eq!(parse_ip("2001:0DB8::1").unwrap(), "2001:db8::1");
		assert!(parse_ip("10.0.0.1; stop").is_err());
		assert!(parse_ip("example.com").is_err());
	}
}
