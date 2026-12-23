use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

static STANDARD_HEADER: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"^\[[^\]]*\] \[[^\]]*/([A-Za-z]+)\]").expect("valid pattern"));
static SHORT_HEADER: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"^\[\d{2}:\d{2}:\d{2} ([A-Za-z]+)\]").expect("valid pattern"));

/// Minecraft before 1.7: `2013-07-01 12:00:00 [INFO] message`.
static LEGACY_HEADER: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} \[([A-Za-z]+)\]").expect("valid pattern"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
	Trace,
	Debug,
	Info,
	Warn,
	Error,
}

fn parse(name: &str) -> Option<LogLevel> {
	match name.to_ascii_uppercase().as_str() {
		"TRACE" => Some(LogLevel::Trace),
		"DEBUG" => Some(LogLevel::Debug),
		"INFO" => Some(LogLevel::Info),
		"WARN" | "WARNING" => Some(LogLevel::Warn),
		"ERROR" | "SEVERE" | "FATAL" => Some(LogLevel::Error),
		_ => None,
	}
}

/// Tracks the level of the entry a line belongs to, so stack trace lines follow their header line.
pub(super) struct LevelTracker {
	current: LogLevel,
}

impl LevelTracker {
	pub(super) fn new() -> Self {
		Self { current: LogLevel::Info }
	}

	pub(super) fn of(&mut self, line: &str) -> LogLevel {
		let named = if line.starts_with('[') {
			STANDARD_HEADER.captures(line).or_else(|| SHORT_HEADER.captures(line))
		} else if line.starts_with(|first: char| first.is_ascii_digit()) {
			LEGACY_HEADER.captures(line)
		} else {
			None
		};
		if let Some(level) = named.and_then(|captures| parse(&captures[1])) {
			self.current = level;
		}
		self.current
	}
}

#[cfg(test)]
mod tests {
	use super::{LevelTracker, LogLevel};

	#[test]
	fn stack_trace_lines_follow_their_header() {
		let mut tracker = LevelTracker::new();
		assert_eq!(tracker.of("[12:00:00] [Server thread/INFO]: hi"), LogLevel::Info);
		assert_eq!(tracker.of("[12:00:01] [Server thread/ERROR]: boom"), LogLevel::Error);
		assert_eq!(tracker.of("java.lang.IllegalStateException: x"), LogLevel::Error);
		assert_eq!(tracker.of("\tat a.b.C.d(C.java:1)"), LogLevel::Error);
		assert_eq!(tracker.of("[12:00:02 WARN]: paper style"), LogLevel::Warn);
		assert_eq!(tracker.of("[12:00:03] [main/FATAL]: end"), LogLevel::Error);
		assert_eq!(tracker.of("[12:00:03] [main/DEBUG]: end"), LogLevel::Debug);
		assert_eq!(tracker.of("2013-07-01 12:00:00 [SEVERE] [ForgeModLoader] old style"), LogLevel::Error);
		assert_eq!(tracker.of("2013-07-01 12:00:01 [WARNING] **** FAILED TO BIND TO PORT!"), LogLevel::Warn);
		assert_eq!(tracker.of("2013-07-01 12:00:02 [INFO] Done"), LogLevel::Info);
	}
}
