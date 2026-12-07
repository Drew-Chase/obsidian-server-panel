use std::sync::LazyLock;

use regex::Regex;

use super::{MsptStat, Reading, TickSource};

const NUMBER: &str = r"([0-9]+(?:\.[0-9]+)?)";

static TICK_QUERY_MSPT: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(&format!(r"(?i)average time per tick:\s*{NUMBER}\s*ms")).expect("valid regex"));
static TICK_QUERY_TARGET: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(&format!(r"(?i)target tick rate:\s*{NUMBER}")).expect("valid regex"));
static PAPER_MSPT: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(&format!(r"(?is)tick times.*?{NUMBER}/{NUMBER}/{NUMBER}")).expect("valid regex"));
static TPS_FROM_LAST: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(&format!(r"(?is)tps from last[^:]*:\s*\*?{NUMBER}")).expect("valid regex"));
static FORGE_OVERALL: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(&format!(r"(?i)overall\s*:\s*mean tick time:\s*{NUMBER}\s*ms\.?\s*mean tps:\s*{NUMBER}")).expect("valid regex")
});
static FORGE_ANY: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(&format!(r"(?i)mean tick time:\s*{NUMBER}\s*ms\.?\s*mean tps:\s*{NUMBER}")).expect("valid regex"));
static LAG_WARNING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^can'?t keep up!").expect("valid regex"));

/// Removes `§` formatting codes and ANSI escapes, which plugins add to command replies.
pub fn strip_format(text: &str) -> String {
	let mut plain = String::with_capacity(text.len());
	let mut chars = text.chars();
	while let Some(character) = chars.next() {
		match character {
			'§' => {
				chars.next();
			}
			'\u{1b}' => {
				if chars.next() == Some('[') {
					for code in chars.by_ref() {
						if ('@'..='~').contains(&code) {
							break;
						}
					}
				}
			}
			_ => plain.push(character),
		}
	}
	plain
}

pub fn is_unknown_command(reply: &str) -> bool {
	let lower = reply.to_ascii_lowercase();
	["unknown command", "unknown or incomplete command", "incorrect argument for command"]
		.iter()
		.any(|marker| lower.contains(marker))
}

fn number(captures: &regex::Captures<'_>, group: usize) -> Option<f32> {
	captures.get(group)?.as_str().parse().ok()
}

pub fn reading(source: TickSource, reply: &str) -> Option<Reading> {
	let text = strip_format(reply);
	match source {
		TickSource::TickQuery => {
			let mspt = number(&TICK_QUERY_MSPT.captures(&text)?, 1)?;
			let target = TICK_QUERY_TARGET.captures(&text).and_then(|captures| number(&captures, 1)).unwrap_or(20.0);
			let tps = if mspt > 0.0 { (1000.0 / mspt).min(target) } else { target };
			Some(Reading { tps: Some(tps), mspt: Some(mspt), stat: MsptStat::Average })
		}
		TickSource::PaperMspt => {
			let mspt = number(&PAPER_MSPT.captures(&text)?, 1)?;
			Some(Reading { tps: None, mspt: Some(mspt), stat: MsptStat::Average })
		}
		TickSource::BukkitTps => {
			let tps = number(&TPS_FROM_LAST.captures(&text)?, 1)?;
			Some(Reading { tps: Some(tps), mspt: None, stat: MsptStat::Average })
		}
		TickSource::ForgeTps | TickSource::NeoForgeTps => {
			let captures = FORGE_OVERALL.captures(&text).or_else(|| FORGE_ANY.captures(&text))?;
			Some(Reading { tps: number(&captures, 2), mspt: number(&captures, 1), stat: MsptStat::Average })
		}
		TickSource::Spark => None,
	}
}

/// The first `]: ` ends the logger prefix, so text after it that a player typed cannot pose as a server line.
pub(super) fn message(line: &str) -> String {
	let plain = strip_format(line);
	plain.split_once("]: ").map_or(plain.as_str(), |(_, message)| message).trim().to_owned()
}

pub fn console_tps(line: &str) -> Option<f32> {
	let message = message(line);
	if !message.to_ascii_lowercase().starts_with("tps from last") {
		return None;
	}
	number(&TPS_FROM_LAST.captures(&message)?, 1)
}

pub fn is_lag_warning(line: &str) -> bool {
	LAG_WARNING.is_match(&message(line))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn strips_section_codes_and_ansi() {
		assert_eq!(strip_format("§6TPS §a*20.0\u{1b}[0m done"), "TPS *20.0 done");
	}

	#[test]
	fn detects_unknown_commands() {
		assert!(is_unknown_command("Unknown or incomplete command, see below for error"));
		assert!(is_unknown_command("§cUnknown command. Type \"/help\" for help."));
		assert!(!is_unknown_command("Average time per tick: 3.2ms"));
	}

	/// Captured over RCON from a vanilla 1.20.4 server. Minecraft joins some lines without a newline.
	const VANILLA_1_20_4_TICK_QUERY: &str = "The game runs normallyTarget tick rate: 20.0 per second.\nAverage time per tick: 0.5ms (Target: 50.0ms)Percentiles: P50: 0.4ms P95: 1.1ms P99: 2.1ms, sample: 100";
	const VANILLA_1_20_4_UNKNOWN: &str = "Unknown or incomplete command, see below for errorspark tps<--[HERE]";

	#[test]
	fn reads_tick_query() {
		let reading = reading(TickSource::TickQuery, VANILLA_1_20_4_TICK_QUERY).unwrap();
		assert_eq!(reading.mspt, Some(0.5));
		assert_eq!(reading.tps, Some(20.0));
		assert!(is_unknown_command(VANILLA_1_20_4_UNKNOWN));
		let slow = reading_for(TickSource::TickQuery, "Average time per tick: 100.0ms (Target: 50.0ms)");
		assert_eq!(slow.tps, Some(10.0));
	}

	fn reading_for(source: TickSource, reply: &str) -> Reading {
		reading(source, reply).unwrap()
	}

	/// Captured over RCON from Paper 1.20.4 build 499.
	const PAPER_1_20_4_MSPT: &str = "§6Server tick times §e(§7avg§e/§7min§e/§7max§e)§6 from last 5s§7,§6 10s§7,§6 1m§e:\n§6◴ §a2.9§7/§a2.1§7/§a4.4§e, §a3.1§7/§a1.8§7/§a7.4§e, §a2.4§7/§a0.4§7/§c127.9\n";
	const PAPER_1_20_4_TPS: &str = "§6TPS from last 1m, 5m, 15m: §a20.0§r, §a20.0§r, §a20.0\n";
	const PAPER_1_20_4_UNKNOWN: &str = "Unknown command. Type \"/help\" for help.\n";

	#[test]
	fn reads_paper_mspt_and_bukkit_tps() {
		assert_eq!(reading_for(TickSource::PaperMspt, PAPER_1_20_4_MSPT).mspt, Some(2.9));
		assert_eq!(reading_for(TickSource::BukkitTps, PAPER_1_20_4_TPS).tps, Some(20.0));
		assert_eq!(reading_for(TickSource::BukkitTps, "§6TPS from last 1m, 5m, 15m: §a*20.0, §a19.9, §a19.8").tps, Some(20.0));
		assert!(is_unknown_command(PAPER_1_20_4_UNKNOWN));
	}

	/// Captured over RCON from NeoForge 20.4.253.
	const NEOFORGE_20_4_TPS: &str = "Dim minecraft:overworld (minecraft:overworld): Mean tick time: 2.117 ms. Mean TPS: 20.000\nDim minecraft:the_nether (minecraft:the_nether): Mean tick time: 0.026 ms. Mean TPS: 20.000\nDim minecraft:the_end (minecraft:the_end): Mean tick time: 0.021 ms. Mean TPS: 20.000\nOverall: Mean tick time: 2.198 ms. Mean TPS: 20.000\n";
	const NEOFORGE_20_4_TICK_QUERY: &str = "The game runs normally\nTarget tick rate: 20.0 per second.\nAverage time per tick: 2.2ms (Target: 50.0ms)\nPercentiles: P50: 1.8ms P95: 4.9ms P99: 6.1ms, sample: 100\n";

	#[test]
	fn reads_the_neoforge_overall_line() {
		let reading = reading_for(TickSource::NeoForgeTps, NEOFORGE_20_4_TPS);
		assert_eq!(reading.mspt, Some(2.198));
		assert_eq!(reading.tps, Some(20.0));
		assert_eq!(reading_for(TickSource::TickQuery, NEOFORGE_20_4_TICK_QUERY).mspt, Some(2.2));
	}

	#[test]
	fn console_lines_need_the_server_prefix() {
		assert_eq!(console_tps("[12:00:00] [Server thread/INFO]: TPS from last 1m, 5m, 15m: *20.0, 19.9, 19.8"), Some(20.0));
		assert_eq!(console_tps("[12:00:00] [Server thread/INFO]: <Bob> TPS from last 1m, 5m, 15m: 1.0"), None);
		assert!(is_lag_warning("[12:00:00] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 2034ms or 40 ticks behind"));
		assert!(!is_lag_warning("[12:00:00] [Server thread/INFO]: <Bob> Can't keep up!"));
	}
}
