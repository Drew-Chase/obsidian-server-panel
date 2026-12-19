use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use obsidian_common::Result;
use serde::Serialize;
use utoipa::ToSchema;

use super::files::LogKind;
use super::reader::LineReader;
use crate::crash;

const LOG_TAIL_LINES: usize = 3000;
const REPORT_BYTES: u64 = 256 * 1024;

#[derive(Debug, Serialize, ToSchema)]
pub struct LogAnalysis {
	/// Plain-language causes and what to do about them.
	pub hints: Vec<String>,
	/// What a crash report says went wrong, as written by the game.
	pub summary: Option<String>,
}

fn summarize(report: &str) -> Option<String> {
	let mut lines = report.lines();
	let description = lines.by_ref().find_map(|line| line.strip_prefix("Description:"))?.trim();
	let exception = lines.map(str::trim).find(|line| !line.is_empty());
	Some(match exception {
		Some(exception) => format!("{description}: {exception}"),
		None => description.to_owned(),
	})
}

pub fn analyze(path: &Path, kind: LogKind) -> Result<LogAnalysis> {
	match kind {
		LogKind::Crash => {
			let mut buffer = Vec::new();
			File::open(path)?.take(REPORT_BYTES).read_to_end(&mut buffer)?;
			let report = String::from_utf8_lossy(&buffer);
			Ok(LogAnalysis { hints: crash::analyze(&[], Some(&report)), summary: summarize(&report) })
		}
		LogKind::Log => {
			let mut tail: VecDeque<String> = VecDeque::with_capacity(LOG_TAIL_LINES);
			for (_, line) in LineReader::open(path)? {
				if tail.len() == LOG_TAIL_LINES {
					tail.pop_front();
				}
				tail.push_back(line);
			}
			Ok(LogAnalysis { hints: crash::analyze(tail.make_contiguous(), None), summary: None })
		}
	}
}

#[cfg(test)]
mod tests {
	use super::{analyze, summarize};
	use crate::logbook::LogKind;

	#[test]
	fn crash_report_gets_a_summary_and_hints() {
		let report = "---- Minecraft Crash Report ----\n\nTime: x\nDescription: Ticking entity\n\njava.lang.NullPointerException: Cannot invoke\n\tat a.B.c\n";
		assert_eq!(summarize(report).unwrap(), "Ticking entity: java.lang.NullPointerException: Cannot invoke");
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("crash.txt");
		std::fs::write(&path, report).unwrap();
		let analysis = analyze(&path, LogKind::Crash).unwrap();
		assert_eq!(analysis.hints.len(), 1);
		assert!(analysis.summary.is_some());
	}

	#[test]
	fn log_analysis_reads_the_end_of_the_file() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("latest.log");
		std::fs::write(&path, "[10:00:00] [Server thread/INFO]: ok\njava.lang.OutOfMemoryError: Java heap space\n").unwrap();
		assert_eq!(analyze(&path, LogKind::Log).unwrap().hints.len(), 1);
	}
}
