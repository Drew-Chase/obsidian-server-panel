//! Keeps players the server would turn away from waking it. A login is not authenticated before the server runs, so a
//! name can be claimed by anyone: this only spares the server from waking for scanners and banned players.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;

use chrono::Utc;
use obsidian_common::Result;

use crate::entries::{self, BANNED_IPS, BANNED_PLAYERS, OPS, WHITELIST};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
	NotWhitelisted,
	Banned,
}

pub(crate) async fn refusal(
	dir: &Path,
	properties: &BTreeMap<String, String>,
	name: &str,
	address: IpAddr,
) -> Result<Option<Refusal>> {
	let now = Utc::now().timestamp();
	let address = address.to_canonical().to_string();
	let banned_ip = entries::read_entries(dir, BANNED_IPS)
		.await?
		.iter()
		.any(|entry| entries::text(entry, "ip") == Some(address.as_str()) && !entries::is_expired(entry, now));
	let banned_name = entries::read_entries(dir, BANNED_PLAYERS)
		.await?
		.iter()
		.any(|entry| entries::matches_player(entry, None, name) && !entries::is_expired(entry, now));
	if banned_ip || banned_name {
		return Ok(Some(Refusal::Banned));
	}
	if properties.get("white-list").is_some_and(|value| value.trim() == "true") {
		for file in [WHITELIST, OPS] {
			if entries::read_entries(dir, file).await?.iter().any(|entry| entries::matches_player(entry, None, name)) {
				return Ok(None);
			}
		}
		return Ok(Some(Refusal::NotWhitelisted));
	}
	Ok(None)
}

#[cfg(test)]
mod tests {
	use std::net::{Ipv4Addr, Ipv6Addr};

	use super::*;

	const HOME: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));

	async fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
		let dir = tempfile::tempdir().unwrap();
		for (name, body) in files {
			tokio::fs::write(dir.path().join(name), body).await.unwrap();
		}
		dir
	}

	fn whitelist_on() -> BTreeMap<String, String> {
		BTreeMap::from([("white-list".to_owned(), "true".to_owned())])
	}

	#[tokio::test]
	async fn anyone_may_wake_an_open_server() {
		let dir = folder(&[]).await;
		assert_eq!(refusal(dir.path(), &BTreeMap::new(), "Steve", HOME).await.unwrap(), None);
	}

	#[tokio::test]
	async fn a_whitelist_admits_listed_players_and_operators() {
		let dir = folder(&[(WHITELIST, r#"[{"uuid":"a","name":"Steve"}]"#), (OPS, r#"[{"uuid":"b","name":"Admin","level":4}]"#)]).await;
		assert_eq!(refusal(dir.path(), &whitelist_on(), "steve", HOME).await.unwrap(), None);
		assert_eq!(refusal(dir.path(), &whitelist_on(), "Admin", HOME).await.unwrap(), None);
		assert_eq!(refusal(dir.path(), &whitelist_on(), "Stranger", HOME).await.unwrap(), Some(Refusal::NotWhitelisted));
	}

	#[tokio::test]
	async fn banned_players_and_addresses_are_refused_until_the_ban_ends() {
		let dir = folder(&[
			(BANNED_PLAYERS, r#"[{"uuid":"a","name":"Griefer","expires":"forever"},{"uuid":"b","name":"Paroled","expires":"2000-01-01 00:00:00 +0000"}]"#),
			(BANNED_IPS, r#"[{"ip":"203.0.113.7","expires":"forever"}]"#),
		])
		.await;
		let elsewhere = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1));
		assert_eq!(refusal(dir.path(), &BTreeMap::new(), "Griefer", elsewhere).await.unwrap(), Some(Refusal::Banned));
		assert_eq!(refusal(dir.path(), &BTreeMap::new(), "Paroled", elsewhere).await.unwrap(), None);
		let mapped = IpAddr::V6(Ipv4Addr::new(203, 0, 113, 7).to_ipv6_mapped());
		assert_eq!(refusal(dir.path(), &BTreeMap::new(), "Steve", mapped).await.unwrap(), Some(Refusal::Banned));
		assert_eq!(refusal(dir.path(), &BTreeMap::new(), "Steve", IpAddr::V6(Ipv6Addr::LOCALHOST)).await.unwrap(), None);
	}
}
