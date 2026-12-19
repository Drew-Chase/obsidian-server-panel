use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;

pub(crate) const ANONYMOUS_UUID: &str = "00000000-0000-0000-0000-000000000000";

static ANSI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("ansi pattern is valid"));
static JOINED: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"^([A-Za-z0-9_.]{1,16})(?: \(formerly known as [A-Za-z0-9_.]{1,16}\))? joined the game$")
		.expect("join pattern is valid")
});
static LEFT: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"^([A-Za-z0-9_.]{1,16}) left the game$").expect("leave pattern is valid"));
/// Bedrock Dedicated Server logs `[2024-05-01 12:00:00:123 INFO] Player connected: Steve, xuid: 2535...`. Gamertags may hold spaces.
static BEDROCK: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"^\[[^\]]*\] Player (connected|disconnected): ([^,\x00-\x1f]{1,32}), xuid: (\d{0,20})").expect("bedrock join pattern is valid")
});
static LISTED: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"^There are \d+ of a max of \d+ players online:(.*)$").expect("list pattern is valid")
});

#[derive(Debug, PartialEq)]
enum Event {
	Joined(String),
	Left(String),
	Bedrock { name: String, xuid: Option<String>, joined: bool },
	Listed(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerChange {
	Joined(String),
	Left(String),
}

pub fn player_change(line: &str) -> Option<PlayerChange> {
	match parse(line)? {
		Event::Joined(name) => Some(PlayerChange::Joined(name)),
		Event::Left(name) => Some(PlayerChange::Left(name)),
		Event::Bedrock { name, joined: true, .. } => Some(PlayerChange::Joined(name)),
		Event::Bedrock { name, joined: false, .. } => Some(PlayerChange::Left(name)),
		Event::Listed(_) => None,
	}
}

#[derive(Debug, Default)]
pub struct Roster {
	names: BTreeMap<String, String>,
	/// Xbox user ids of the Bedrock players seen this run, which `permissions.json` needs to make one an operator.
	xuids: BTreeMap<String, String>,
}

impl Roster {
	pub fn observe(&mut self, line: &str) {
		match parse(line) {
			Some(Event::Joined(name)) => {
				self.names.insert(name.to_ascii_lowercase(), name);
			}
			Some(Event::Left(name)) => {
				self.names.remove(&name.to_ascii_lowercase());
			}
			Some(Event::Bedrock { name, xuid, joined }) => {
				let key = name.to_ascii_lowercase();
				if let Some(xuid) = xuid {
					self.xuids.insert(key.clone(), xuid);
				}
				if joined {
					self.names.insert(key, name);
				} else {
					self.names.remove(&key);
				}
			}
			Some(Event::Listed(names)) => {
				self.names = names.into_iter().map(|name| (name.to_ascii_lowercase(), name)).collect();
			}
			None => {}
		}
	}

	pub fn clear(&mut self) {
		self.names.clear();
		self.xuids.clear();
	}

	pub fn names(&self) -> impl Iterator<Item = &String> {
		self.names.values()
	}

	pub fn xuid(&self, name: &str) -> Option<&str> {
		self.xuids.get(&name.to_ascii_lowercase()).map(String::as_str)
	}
}

/// The first `]: ` ends the logger prefix; anything after it is message text a player may control.
fn parse(line: &str) -> Option<Event> {
	let plain = ANSI.replace_all(line, "");
	if let Some(captures) = BEDROCK.captures(plain.trim()) {
		let xuid = Some(captures[3].to_owned()).filter(|xuid| !xuid.is_empty());
		return Some(Event::Bedrock { name: captures[2].trim().to_owned(), xuid, joined: &captures[1] == "connected" });
	}
	let message = plain.split_once("]: ").map_or(plain.as_ref(), |(_, message)| message).trim();
	if let Some(captures) = JOINED.captures(message) {
		return Some(Event::Joined(captures[1].to_owned()));
	}
	if let Some(captures) = LEFT.captures(message) {
		return Some(Event::Left(captures[1].to_owned()));
	}
	let captures = LISTED.captures(message)?;
	let names = captures[1].split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect();
	Some(Event::Listed(names))
}

#[cfg(test)]
mod tests {
	use super::{Event, PlayerChange, Roster, parse, player_change};

	#[test]
	fn parses_join_and_leave_lines() {
		assert_eq!(
			parse("[18:30:50] [Server thread/INFO]: Shroototem joined the game"),
			Some(Event::Joined("Shroototem".into()))
		);
		assert_eq!(
			parse("[18:30:50] [Server thread/INFO] [minecraft/MinecraftServer]: Steve left the game"),
			Some(Event::Left("Steve".into()))
		);
		assert_eq!(
			parse("[12:00:00 INFO]: \x1b[0;33;22mAlex (formerly known as Al) joined the game\x1b[m"),
			Some(Event::Joined("Alex".into()))
		);
	}

	#[test]
	fn ignores_chat_that_imitates_joins() {
		assert_eq!(parse("[Server thread/INFO]: <Bob> Steve joined the game"), None);
		assert_eq!(parse("[Server thread/INFO]: [Bob] x]: Steve joined the game"), None);
	}

	#[test]
	fn reports_joins_and_leaves_but_not_lists() {
		assert_eq!(player_change("[Server thread/INFO]: Steve joined the game"), Some(PlayerChange::Joined("Steve".into())));
		assert_eq!(player_change("[Server thread/INFO]: Steve left the game"), Some(PlayerChange::Left("Steve".into())));
		assert_eq!(player_change("[Server thread/INFO]: There are 0 of a max of 20 players online: "), None);
	}

	#[test]
	fn bedrock_connects_carry_the_xbox_id() {
		let mut roster = Roster::default();
		roster.observe("[2026-12-19 10:00:00:123 INFO] Player connected: Big Steve, xuid: 2535416209999999");
		assert_eq!(roster.names().cloned().collect::<Vec<_>>(), ["Big Steve"]);
		assert_eq!(roster.xuid("big steve"), Some("2535416209999999"));
		assert_eq!(
			player_change("[2026-12-19 10:05:00:001 INFO] Player disconnected: Big Steve, xuid: 2535416209999999, pfid: abc"),
			Some(PlayerChange::Left("Big Steve".into()))
		);
		roster.observe("[2026-12-19 10:05:00:001 INFO] Player disconnected: Big Steve, xuid: 2535416209999999, pfid: abc");
		assert_eq!(roster.names().count(), 0);
		assert_eq!(parse("[12:00:00] [Server thread/INFO]: <Bob> Player connected: Eve, xuid: 1"), None);
	}

	#[test]
	fn list_output_replaces_the_roster() {
		let mut roster = Roster::default();
		roster.observe("[Server thread/INFO]: Ghost joined the game");
		roster.observe("[18:30:50] [Server thread/INFO]: There are 2 of a max of 20 players online: Shroototem, dcman58");
		assert_eq!(roster.names().cloned().collect::<Vec<_>>(), ["dcman58", "Shroototem"]);
		roster.observe("[Server thread/INFO]: There are 0 of a max of 20 players online: ");
		assert_eq!(roster.names().count(), 0);
	}
}
