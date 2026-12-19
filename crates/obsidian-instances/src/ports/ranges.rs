//! Per-user port ranges. A user with a range gets every server and map port from it; everyone else picks from
//! [`super::DEFAULT_PORT`] upward and stays out of the ranges handed to others. `OBSIDIAN_PORT_RANGES` pins ranges by
//! username, which wins over the stored ones and cannot be changed in the panel.

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use obsidian_common::{CommonError, Result, UserId};
use serde::Serialize;
use utoipa::ToSchema;

use super::range::PortRange;
use crate::manager::InstanceManager;

pub(crate) type PortPins = RwLock<HashMap<String, PortRange>>;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UserPortRange {
	pub user_id: UserId,
	pub username: String,
	pub range: PortRange,
	/// Set by `OBSIDIAN_PORT_RANGES`, so it cannot be changed in the panel.
	pub pinned: bool,
}

pub(crate) fn own(ranges: &[UserPortRange], user: UserId) -> Option<&UserPortRange> {
	ranges.iter().find(|range| range.user_id == user)
}

/// Refuses a port the owner may not choose: outside their own range, or inside someone else's when they have none.
pub(crate) fn check(ranges: &[UserPortRange], owner: UserId, port: u16) -> Result<()> {
	match own(ranges, owner) {
		Some(own) if !own.range.contains(port) => Err(CommonError::Invalid(format!(
			"port {port} is outside the port range {} given to this server's owner",
			own.range
		))),
		Some(_) => Ok(()),
		None if ranges.iter().any(|other| other.range.contains(port)) => {
			Err(CommonError::Conflict(format!("port {port} is reserved for another user's servers")))
		}
		None => Ok(()),
	}
}

/// The ports a new server of `owner` may get, in the order they are tried.
pub(crate) fn candidates(ranges: &[UserPortRange], owner: UserId) -> Box<dyn Iterator<Item = u16> + Send + '_> {
	match own(ranges, owner) {
		Some(own) => Box::new(own.range.ports()),
		None => Box::new(
			(super::DEFAULT_PORT..=u16::MAX)
				.filter(|port| !obsidian_rcon::RCON_PORTS.contains(port))
				.filter(|port| !ranges.iter().any(|other| other.range.contains(*port))),
		),
	}
}

impl InstanceManager {
	/// Pins ranges by username, replacing earlier pins. Refuses overlapping ranges and a user named twice.
	pub fn pin_port_ranges(&self, assignments: &[(String, PortRange)]) -> Result<()> {
		let mut pins = HashMap::new();
		for (index, (username, range)) in assignments.iter().enumerate() {
			range.validate()?;
			if let Some((other, _)) = assignments[..index].iter().find(|(_, earlier)| earlier.overlaps(*range)) {
				return Err(CommonError::Invalid(format!("the port ranges of {other} and {username} overlap")));
			}
			if pins.insert(username.to_lowercase(), *range).is_some() {
				return Err(CommonError::Invalid(format!("{username} is given two port ranges")));
			}
		}
		*self.port_pins.write().unwrap_or_else(PoisonError::into_inner) = pins;
		Ok(())
	}

	pub async fn port_ranges(&self) -> Result<Vec<UserPortRange>> {
		if self.is_hosted() {
			return Ok(Vec::new());
		}
		let rows: Vec<(UserId, String, Option<i64>, Option<i64>)> =
			sqlx::query_as("SELECT id, username, port_range_start, port_range_end FROM users ORDER BY id")
				.fetch_all(self.db.pool())
				.await?;
		let pins = self.port_pins.read().unwrap_or_else(PoisonError::into_inner);
		Ok(rows
			.into_iter()
			.filter_map(|(user_id, username, start, end)| {
				if let Some(range) = pins.get(&username.to_lowercase()) {
					return Some(UserPortRange { user_id, username, range: *range, pinned: true });
				}
				let range = PortRange { start: u16::try_from(start?).ok()?, end: u16::try_from(end?).ok()? };
				range.validate().ok()?;
				if pins.values().any(|pinned| pinned.overlaps(range)) {
					return None;
				}
				Some(UserPortRange { user_id, username, range, pinned: false })
			})
			.collect())
	}

	pub async fn port_range(&self, user: UserId) -> Result<Option<UserPortRange>> {
		Ok(self.port_ranges().await?.into_iter().find(|range| range.user_id == user))
	}

	pub(crate) async fn check_owner_port(&self, owner: UserId, port: u16) -> Result<()> {
		self.check_port_reach(owner, port, obsidian_net::Protocol::Tcp, super::Reach::Routed).await
	}

	/// Stores a user's range, or clears it with `None`, then moves their servers and maps into it. Refused when the
	/// range overlaps another user's or has fewer free ports than their servers need.
	pub async fn set_port_range(&self, user: UserId, range: Option<PortRange>) -> Result<Vec<super::moves::PortMove>> {
		self.refuse_when_hosted("port ranges")?;
		let username: String = sqlx::query_scalar("SELECT username FROM users WHERE id = ?")
			.bind(user)
			.fetch_optional(self.db.pool())
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("user {user}")))?;
		let ranges = self.port_ranges().await?;
		if own(&ranges, user).is_some_and(|own| own.pinned) {
			return Err(CommonError::Conflict(format!("the port range of {username} is set by OBSIDIAN_PORT_RANGES")));
		}
		if let Some(range) = range {
			range.validate()?;
			if let Some(other) = ranges.iter().find(|other| other.user_id != user && other.range.overlaps(range)) {
				return Err(CommonError::Conflict(format!("{range} overlaps the range {} of {}", other.range, other.username)));
			}
			self.ensure_room(user, range).await?;
		}
		sqlx::query("UPDATE users SET port_range_start = ?, port_range_end = ? WHERE id = ?")
			.bind(range.map(|range| i64::from(range.start)))
			.bind(range.map(|range| i64::from(range.end)))
			.bind(user)
			.execute(self.db.pool())
			.await?;
		match range {
			Some(range) => Ok(self.move_into_range(user, range).await),
			None => Ok(Vec::new()),
		}
	}

	/// Moves the servers of every user with a pinned range into it. Runs at boot, where a server that does not fit
	/// is logged and refused at its next start rather than stopping the panel.
	pub async fn apply_pinned_port_ranges(&self) {
		let ranges = match self.port_ranges().await {
			Ok(ranges) => ranges,
			Err(error) => return tracing::warn!(%error, "could not read the port ranges"),
		};
		self.warn_about_shadowed_ranges(&ranges).await;
		for pinned in ranges.iter().filter(|range| range.pinned) {
			for moved in self.move_into_range(pinned.user_id, pinned.range).await {
				match (moved.to, &moved.error) {
					(Some(to), _) => tracing::info!(instance = moved.instance_id, from = moved.from, to, purpose = %moved.purpose, "moved into the pinned port range"),
					(None, error) => tracing::warn!(instance = moved.instance_id, port = moved.from, purpose = %moved.purpose, error = ?error, "left outside the pinned port range"),
				}
			}
		}
	}

	async fn warn_about_shadowed_ranges(&self, ranges: &[UserPortRange]) {
		let stored: Vec<(UserId, String, i64, i64)> = match sqlx::query_as(
			"SELECT id, username, port_range_start, port_range_end FROM users WHERE port_range_start IS NOT NULL AND port_range_end IS NOT NULL",
		)
		.fetch_all(self.db.pool())
		.await
		{
			Ok(stored) => stored,
			Err(error) => return tracing::warn!(%error, "could not read the stored port ranges"),
		};
		for (user_id, username, start, end) in stored {
			if own(ranges, user_id).is_some() {
				continue;
			}
			tracing::warn!(user = %username, start, end, "a stored port range overlaps one pinned by OBSIDIAN_PORT_RANGES and is ignored");
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ranges() -> Vec<UserPortRange> {
		vec![UserPortRange { user_id: 1, username: "alice".into(), range: PortRange { start: 30000, end: 30001 }, pinned: false }]
	}

	#[test]
	fn a_ranged_owner_stays_inside_their_range() {
		let ranges = ranges();
		assert!(check(&ranges, 1, 30001).is_ok());
		assert!(matches!(check(&ranges, 1, 25565), Err(CommonError::Invalid(message)) if message.contains("30000-30001")));
		assert_eq!(candidates(&ranges, 1).collect::<Vec<_>>(), vec![30000, 30001]);
	}

	#[test]
	fn others_stay_out_of_assigned_ranges() {
		let ranges = ranges();
		assert!(check(&ranges, 2, 25565).is_ok());
		assert!(matches!(check(&ranges, 2, 30000), Err(CommonError::Conflict(_))));
		assert!(candidates(&ranges, 2).take(70_000).all(|port| !(30000..=30001).contains(&port)));
		assert_eq!(candidates(&ranges, 2).next(), Some(super::super::DEFAULT_PORT));
	}
}
