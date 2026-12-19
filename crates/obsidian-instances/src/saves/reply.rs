//! Reads the console reply to `save-all flush` across server generations. Only the message after the logger prefix is
//! matched, from its start, so chat that quotes a reply cannot end the wait early.

use std::sync::LazyLock;

use regex::Regex;

use crate::ticks::strip_format;

/// 1.13+ says "Saved the game", 1.3 to 1.12 "Saved the world", and Beta, 1.0 to 1.2 and Bukkit before 1.7 "Save complete.".
const SAVED: [&str; 3] = ["Saved the game", "Saved the world", "Save complete"];
const FAILED: [&str; 2] = ["Unable to save the game", "Saving failed"];
/// Proxies and other custom jars have no save command, so there is nothing to wait for.
const UNSUPPORTED: [&str; 5] = [
	"Unknown or incomplete command",
	"Unknown command",
	"Unknown console command",
	"Command not found",
	"This command does not exist",
];

/// The java.util.logging format of servers before 1.7, `2013-07-01 12:34:56 [INFO] message`, and of BungeeCord without the date.
static LEGACY_PREFIX: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"^(?:\d{4}-\d{2}-\d{2} )?\d{2}:\d{2}:\d{2} \[[A-Z]+\] ").expect("legacy log prefix is valid"));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveReply {
	Saved,
	Failed,
	Unsupported,
}

pub(crate) fn save_reply(line: &str) -> Option<SaveReply> {
	let plain = strip_format(line);
	let message = speaker_removed(message(&plain));
	let starts = |markers: &[&str]| markers.iter().any(|marker| message.starts_with(marker));
	if starts(&SAVED) {
		Some(SaveReply::Saved)
	} else if starts(&FAILED) {
		Some(SaveReply::Failed)
	} else if starts(&UNSUPPORTED) {
		Some(SaveReply::Unsupported)
	} else {
		None
	}
}

fn message(line: &str) -> &str {
	if let Some(prefix) = LEGACY_PREFIX.find(line) {
		return line[prefix.end()..].trim();
	}
	line.split_once("]: ").map_or(line, |(_, message)| message).trim()
}

/// Old consoles print `CONSOLE: Save complete.`, and a save someone else runs is echoed as `[Rcon: Saved the game]`.
fn speaker_removed(message: &str) -> &str {
	if let Some(rest) = message.strip_prefix("CONSOLE: ") {
		return rest;
	}
	let Some((speaker, rest)) = message.strip_prefix('[').and_then(|inner| inner.split_once(": ")) else {
		return message;
	};
	if speaker.is_empty() || speaker.contains([' ', ']']) {
		return message;
	}
	rest
}

#[cfg(test)]
mod tests {
	use super::{SaveReply, save_reply};

	#[test]
	fn modern_servers_save_the_game() {
		let lines = [
			"[12:00:00] [Server thread/INFO]: Saved the game",
			"[12:00:00 INFO]: Saved the game",
			"[19Dec2026 12:00:00.123] [Server thread/INFO] [net.minecraft.server.MinecraftServer/]: Saved the game",
			"[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Saved the game",
			"[12:00:00 INFO]: \u{1b}[0;37;22mSaved the game\u{1b}[m",
		];
		for line in lines {
			assert_eq!(save_reply(line), Some(SaveReply::Saved), "{line}");
		}
	}

	#[test]
	fn servers_from_1_3_to_1_12_save_the_world() {
		let lines = [
			"[12:00:00] [Server thread/INFO]: Saved the world",
			"[12:00:00 INFO]: Saved the world",
			"[12:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Saved the world",
			"2013-07-01 12:00:00 [INFO] Saved the world",
		];
		for line in lines {
			assert_eq!(save_reply(line), Some(SaveReply::Saved), "{line}");
		}
	}

	#[test]
	fn beta_and_early_release_servers_report_save_complete() {
		assert_eq!(save_reply("2011-11-18 12:00:00 [INFO] CONSOLE: Save complete."), Some(SaveReply::Saved));
		assert_eq!(save_reply("2013-07-01 12:00:00 [INFO] Save complete."), Some(SaveReply::Saved));
	}

	#[test]
	fn a_save_run_by_someone_else_counts() {
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: [Rcon: Saved the game]"), Some(SaveReply::Saved));
	}

	#[test]
	fn progress_lines_do_not_end_the_wait() {
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: Saving the game (this may take a moment!)"), None);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: Saving..."), None);
		assert_eq!(save_reply("2013-07-01 12:00:00 [INFO] CONSOLE: Forcing save.."), None);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: Automatic saving is now disabled"), None);
	}

	#[test]
	fn chat_cannot_fake_a_save() {
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: <Bob> Saved the game"), None);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: [Server] Saved the game"), None);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: [Server] x: Saved the game"), None);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: <Bob> x]: Saved the game"), None);
	}

	#[test]
	fn failures_end_the_wait() {
		assert_eq!(
			save_reply("[12:00:00] [Server thread/INFO]: Unable to save the game (is there enough disk space?)"),
			Some(SaveReply::Failed)
		);
		assert_eq!(save_reply("[12:00:00] [Server thread/INFO]: Saving failed: disk full"), Some(SaveReply::Failed));
	}

	#[test]
	fn servers_without_save_all_end_the_wait() {
		let lines = [
			"[12:00:00] [Server thread/INFO]: Unknown or incomplete command, see below for error",
			"[12:00:00] [Server thread/INFO]: Unknown command. Try /help for a list of commands",
			"[12:00:00 INFO]: Unknown command. Type \"/help\" for help.",
			"2011-11-18 12:00:00 [INFO] Unknown console command. Type \"help\" for help.",
			"12:00:00 [INFO] Command not found",
			"[12:00:00 INFO]: This command does not exist.",
		];
		for line in lines {
			assert_eq!(save_reply(line), Some(SaveReply::Unsupported), "{line}");
		}
	}
}
