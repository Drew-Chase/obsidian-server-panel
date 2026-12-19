use std::path::Path;

use chrono::{DateTime, TimeZone, Utc};
use obsidian_common::Result;
use serde_json::{Map, Value, json};

use crate::model::BanDetails;

pub(crate) const OPS: &str = "ops.json";
pub(crate) const WHITELIST: &str = "whitelist.json";
pub(crate) const BANNED_PLAYERS: &str = "banned-players.json";
pub(crate) const BANNED_IPS: &str = "banned-ips.json";
pub(crate) const USERCACHE: &str = "usercache.json";

const TIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S %z";
const DEFAULT_REASON: &str = "Banned by an operator.";
const SOURCE: &str = "Obsidian";
const FOREVER: &str = "forever";

pub(crate) async fn read_entries(dir: &Path, file: &str) -> Result<Vec<Value>> {
	match tokio::fs::read(dir.join(file)).await {
		Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
		Err(error) => Err(error.into()),
	}
}

pub(crate) async fn edit_entries(dir: &Path, file: &str, change: impl FnOnce(&mut Vec<Value>)) -> Result<()> {
	let mut entries = read_entries(dir, file).await?;
	change(&mut entries);
	tokio::fs::write(dir.join(file), serde_json::to_vec_pretty(&entries)?).await?;
	Ok(())
}

pub(crate) fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
	entry.get(key)?.as_str()
}

pub(crate) fn matches_player(entry: &Value, uuid: Option<&str>, name: &str) -> bool {
	let same_uuid = uuid.is_some_and(|uuid| text(entry, "uuid").is_some_and(|known| known.eq_ignore_ascii_case(uuid)));
	let same_name = text(entry, "name").is_some_and(|known| known.eq_ignore_ascii_case(name));
	same_uuid || same_name
}

pub(crate) async fn upsert_player(dir: &Path, file: &str, uuid: &str, name: &str, extra: Value) -> Result<()> {
	edit_entries(dir, file, |entries| {
		entries.retain(|entry| !matches_player(entry, Some(uuid), name));
		let mut entry = json!({ "uuid": uuid, "name": name });
		if let (Value::Object(target), Value::Object(extra)) = (&mut entry, extra) {
			target.extend(extra);
		}
		entries.push(entry);
	})
	.await
}

pub(crate) async fn remove_player(dir: &Path, file: &str, name: &str) -> Result<()> {
	edit_entries(dir, file, |entries| entries.retain(|entry| !matches_player(entry, None, name))).await
}

pub(crate) fn expiry(entry: &Value) -> Option<i64> {
	let stamp = text(entry, "expires")?;
	DateTime::parse_from_str(stamp, TIME_FORMAT).ok().map(|time| time.timestamp())
}

pub(crate) fn is_expired(entry: &Value, now: i64) -> bool {
	expiry(entry).is_some_and(|expires| expires <= now)
}

pub(crate) fn details(entry: &Value) -> BanDetails {
	BanDetails {
		reason: text(entry, "reason").map(str::to_owned),
		source: text(entry, "source").map(str::to_owned),
		created: text(entry, "created")
			.and_then(|stamp| DateTime::parse_from_str(stamp, TIME_FORMAT).ok())
			.map(|time| time.timestamp()),
		expires: expiry(entry),
	}
}

pub(crate) fn ban_fields(reason: Option<&str>, expires: Option<i64>) -> Map<String, Value> {
	let stamp = |seconds: i64| Utc.timestamp_opt(seconds, 0).single().unwrap_or_default().format(TIME_FORMAT).to_string();
	let Value::Object(fields) = json!({
		"created": stamp(Utc::now().timestamp()),
		"source": SOURCE,
		"expires": expires.map_or_else(|| FOREVER.to_owned(), stamp),
		"reason": reason.unwrap_or(DEFAULT_REASON),
	}) else {
		unreachable!("a json object literal is an object")
	};
	fields
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ban_fields_round_trip_through_the_vanilla_format() {
		let entry = Value::Object(ban_fields(Some("griefing"), Some(1_800_000_000)));
		let parsed = details(&entry);
		assert_eq!(parsed.expires, Some(1_800_000_000));
		assert_eq!(parsed.reason.as_deref(), Some("griefing"));
		assert!(is_expired(&entry, 1_800_000_001));
		assert!(!is_expired(&entry, 1_799_999_999));
	}

	#[test]
	fn permanent_bans_never_expire() {
		let entry = Value::Object(ban_fields(None, None));
		assert_eq!(details(&entry).expires, None);
		assert!(!is_expired(&entry, i64::MAX));
		assert_eq!(details(&entry).reason.as_deref(), Some(DEFAULT_REASON));
	}
}
