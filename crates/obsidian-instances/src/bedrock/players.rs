//! Bedrock players live in `allowlist.json` (by gamertag, with the Xbox user id the server fills in on join) and
//! `permissions.json` (by Xbox user id only). The panel edits the files and, while the server runs, asks it to reload
//! them, so a player who never joined can still be allowed in. Bedrock Dedicated Server has no bans.

use std::collections::BTreeMap;

use obsidian_common::{CommonError, Result};
use serde_json::{Value, json};

use crate::entries::{self, edit_entries, read_entries};
use crate::manager::InstanceManager;
use crate::model::{Instance, Player, PlayerAction};

const ALLOWLIST: &str = "allowlist.json";
const PERMISSIONS: &str = "permissions.json";
const OPERATOR: &str = "operator";
const MAX_NAME: usize = 32;

pub(crate) fn validate_gamertag(name: &str) -> Result<&str> {
	let name = name.trim();
	let valid = !name.is_empty()
		&& name.chars().count() <= MAX_NAME
		&& name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '#' | '.'));
	if valid { Ok(name) } else { Err(CommonError::Invalid(format!("'{name}' is not a valid gamertag"))) }
}

fn is_xuid(value: &str) -> bool {
	!value.is_empty() && value.len() <= 20 && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn same_name(entry: &Value, name: &str) -> bool {
	entries::text(entry, "name").is_some_and(|known| known.eq_ignore_ascii_case(name))
}

fn blank(name: String) -> Player {
	Player { name, uuid: None, online: false, op: false, whitelisted: false, banned: false, ban: None }
}

fn operators(permissions: &[Value]) -> impl Iterator<Item = &str> {
	permissions
		.iter()
		.filter(|entry| entries::text(entry, "permission") == Some(OPERATOR))
		.filter_map(|entry| entries::text(entry, "xuid"))
}

fn merge(allowlist: &[Value], permissions: &[Value], seen: &BTreeMap<String, String>, online: Vec<String>) -> Vec<Player> {
	let mut players: BTreeMap<String, Player> = BTreeMap::new();
	let mut names_by_xuid: BTreeMap<String, String> = seen.iter().map(|(name, xuid)| (xuid.clone(), name.clone())).collect();
	for entry in allowlist {
		let Some(name) = entries::text(entry, "name") else { continue };
		if let Some(xuid) = entries::text(entry, "xuid").filter(|xuid| is_xuid(xuid)) {
			names_by_xuid.insert(xuid.to_owned(), name.to_owned());
		}
		players.entry(name.to_ascii_lowercase()).or_insert_with(|| blank(name.to_owned())).whitelisted = true;
	}
	for name in online {
		players.entry(name.to_ascii_lowercase()).or_insert_with(|| blank(name)).online = true;
	}
	for xuid in operators(permissions) {
		let name = names_by_xuid.get(xuid).cloned().unwrap_or_else(|| xuid.to_owned());
		players.entry(name.to_ascii_lowercase()).or_insert_with(|| blank(name)).op = true;
	}
	players.into_values().collect()
}

impl InstanceManager {
	pub(crate) async fn bedrock_players(&self, instance: &Instance, online: Vec<String>) -> Result<Vec<Player>> {
		let allowlist = read_entries(&instance.directory, ALLOWLIST).await?;
		let permissions = read_entries(&instance.directory, PERMISSIONS).await?;
		let seen = self.seen_xuids(instance.id, &online);
		Ok(merge(&allowlist, &permissions, &seen, online))
	}

	fn seen_xuids(&self, id: obsidian_common::InstanceId, names: &[String]) -> BTreeMap<String, String> {
		let live = self.live();
		let Some(live) = live.get(&id) else { return BTreeMap::new() };
		names.iter().filter_map(|name| Some((name.clone(), live.roster.xuid(name)?.to_owned()))).collect()
	}

	/// The Xbox user id for `name`: the id itself, the one the server wrote into the allow list, or the one it logged
	/// when the player joined during this run.
	async fn xuid_of(&self, instance: &Instance, name: &str) -> Result<String> {
		if is_xuid(name) {
			return Ok(name.to_owned());
		}
		let allowlist = read_entries(&instance.directory, ALLOWLIST).await?;
		let listed = allowlist.iter().find(|entry| same_name(entry, name)).and_then(|entry| entries::text(entry, "xuid"));
		if let Some(xuid) = listed.filter(|xuid| is_xuid(xuid)) {
			return Ok(xuid.to_owned());
		}
		self.live()
			.get(&instance.id)
			.and_then(|live| live.roster.xuid(name).map(str::to_owned))
			.ok_or_else(|| {
				CommonError::Conflict(format!(
					"Bedrock knows operators only by their Xbox user id, and {name} has not joined yet. Let them join once, or enter the id instead of the name"
				))
			})
	}

	pub(crate) async fn bedrock_player_action(&self, instance: &Instance, name: &str, action: PlayerAction) -> Result<()> {
		let name = validate_gamertag(name)?;
		let running = self.is_active_instance(instance.id);
		let dir = &instance.directory;
		let reload = match action {
			PlayerAction::Whitelist => {
				edit_entries(dir, ALLOWLIST, |list| {
					if !list.iter().any(|entry| same_name(entry, name)) {
						list.push(json!({ "ignoresPlayerLimit": false, "name": name }));
					}
				})
				.await?;
				"allowlist reload"
			}
			PlayerAction::Unwhitelist => {
				edit_entries(dir, ALLOWLIST, |list| list.retain(|entry| !same_name(entry, name))).await?;
				"allowlist reload"
			}
			PlayerAction::Op | PlayerAction::Deop => {
				let xuid = self.xuid_of(instance, name).await?;
				let promote = matches!(action, PlayerAction::Op);
				edit_entries(dir, PERMISSIONS, |list| {
					list.retain(|entry| entries::text(entry, "xuid") != Some(xuid.as_str()));
					if promote {
						list.push(json!({ "permission": OPERATOR, "xuid": xuid }));
					}
				})
				.await?;
				"permission reload"
			}
			PlayerAction::Kick if running => return self.send_command(instance.id, &format!("kick \"{name}\"")).await,
			PlayerAction::Kick => return Err(CommonError::Conflict(format!("{name} is not online"))),
			PlayerAction::Ban | PlayerAction::Pardon => {
				return Err(CommonError::Invalid(
					"Bedrock Dedicated Server has no bans; take the player off the allow list and turn on allow-list instead".into(),
				));
			}
		};
		if running {
			self.send_command(instance.id, reload).await?;
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn gamertags_may_hold_spaces_but_not_quotes() {
		assert_eq!(validate_gamertag(" Big Steve ").unwrap(), "Big Steve");
		assert!(validate_gamertag("Steve#1234").is_ok());
		for bad in ["", "a\"b", "kick @a", &"x".repeat(MAX_NAME + 1)] {
			assert!(validate_gamertag(bad).is_err(), "{bad}");
		}
	}

	#[test]
	fn operators_are_named_through_the_allow_list() {
		let allowlist = vec![json!({"name": "Big Steve", "xuid": "2535000000000001", "ignoresPlayerLimit": false}), json!({"name": "Alex"})];
		let permissions = vec![
			json!({"permission": "operator", "xuid": "2535000000000001"}),
			json!({"permission": "operator", "xuid": "2535000000000009"}),
			json!({"permission": "member", "xuid": "2535000000000002"}),
		];
		let players = merge(&allowlist, &permissions, &BTreeMap::new(), vec!["Alex".into()]);
		let find = |name: &str| players.iter().find(|player| player.name == name).unwrap();
		assert!(find("Big Steve").op && find("Big Steve").whitelisted);
		assert!(find("Alex").online && !find("Alex").op);
		assert!(find("2535000000000009").op);
		assert_eq!(players.len(), 3);
	}
}
