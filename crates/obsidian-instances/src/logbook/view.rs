use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use obsidian_common::{CommonError, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::files::LogFile;
use super::level::{LevelTracker, LogLevel};
use super::reader::LineReader;

pub const MAX_QUERY_CHARS: usize = 200;
pub const DEFAULT_PAGE_LINES: usize = 500;
pub const MAX_PAGE_LINES: usize = 2000;

const READ_BUDGET_BYTES: u64 = 512 * 1024 * 1024;
const SEARCH_TIME_BUDGET: Duration = Duration::from_secs(10);
const SNIPPET_CHARS: usize = 240;
const REGEX_SIZE_LIMIT: usize = 1 << 20;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogLine {
	/// One-based line number in the file.
	pub number: u32,
	pub text: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogPage {
	/// Lines that match the filters.
	pub total: usize,
	/// Index of the first returned line among the matching ones.
	pub offset: usize,
	pub lines: Vec<LogLine>,
	/// True when the read budget stopped the scan before the end of the file.
	pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogHit {
	pub path: String,
	pub name: String,
	pub line: u32,
	pub snippet: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LogSearchResult {
	pub hits: Vec<LogHit>,
	/// True when a limit or time budget stopped the search early.
	pub truncated: bool,
}

#[derive(Debug, Default, Deserialize)]
pub struct ViewOptions {
	pub text: Option<String>,
	pub regex: bool,
	pub min_level: Option<LogLevel>,
	/// Index among the matching lines. Omitted means the last page.
	pub offset: Option<usize>,
	pub limit: usize,
}

pub fn matcher(text: &str, regex: bool) -> Result<Regex> {
	let text = text.trim();
	if text.is_empty() || text.chars().count() > MAX_QUERY_CHARS {
		return Err(CommonError::Invalid(format!("query must be 1 to {MAX_QUERY_CHARS} characters")));
	}
	let pattern = if regex { text.to_owned() } else { regex::escape(text) };
	RegexBuilder::new(&pattern)
		.case_insensitive(true)
		.size_limit(REGEX_SIZE_LIMIT)
		.build()
		.map_err(|error| CommonError::Invalid(format!("invalid pattern: {error}")))
}

pub fn view(path: &Path, options: &ViewOptions) -> Result<LogPage> {
	let pattern = options.text.as_deref().filter(|text| !text.trim().is_empty()).map(|text| matcher(text, options.regex)).transpose()?;
	let limit = options.limit.clamp(1, MAX_PAGE_LINES);
	let mut reader = LineReader::open(path)?;
	let mut tracker = LevelTracker::new();
	let mut window: VecDeque<(u32, String)> = VecDeque::new();
	let mut total = 0usize;
	let mut truncated = false;
	while let Some((number, line)) = reader.next_line() {
		if reader.bytes_read() > READ_BUDGET_BYTES {
			truncated = true;
			break;
		}
		let level = tracker.of(&line);
		if options.min_level.is_some_and(|min| level < min) || pattern.as_ref().is_some_and(|p| !p.is_match(&line)) {
			continue;
		}
		let index = total;
		total += 1;
		match options.offset {
			Some(offset) if index >= offset && window.len() < limit => window.push_back((number, line)),
			Some(_) => {}
			None => {
				if window.len() == limit {
					window.pop_front();
				}
				window.push_back((number, line));
			}
		}
	}
	let offset = options.offset.unwrap_or_else(|| total.saturating_sub(window.len()));
	Ok(LogPage {
		total,
		offset,
		lines: window.into_iter().map(|(number, text)| LogLine { number, text }).collect(),
		truncated,
	})
}

fn snippet(line: &str, found: regex::Match) -> String {
	if line.chars().count() <= SNIPPET_CHARS {
		return line.trim().to_owned();
	}
	let start_chars = line[..found.start()].chars().count().saturating_sub(SNIPPET_CHARS / 4);
	line.chars().skip(start_chars).take(SNIPPET_CHARS).collect::<String>().trim().to_owned()
}

pub fn search(root: &Path, files: &[LogFile], text: &str, regex: bool, limit: usize) -> Result<LogSearchResult> {
	let pattern = matcher(text, regex)?;
	let deadline = Instant::now() + SEARCH_TIME_BUDGET;
	let mut budget = READ_BUDGET_BYTES;
	let mut hits = Vec::new();
	let mut truncated = false;
	'files: for file in files {
		let Ok(mut reader) = LineReader::open(&root.join(&file.path)) else { continue };
		while let Some((number, line)) = reader.next_line() {
			if let Some(found) = pattern.find(&line) {
				if hits.len() == limit {
					truncated = true;
					break 'files;
				}
				hits.push(LogHit { path: file.path.clone(), name: file.name.clone(), line: number, snippet: snippet(&line, found) });
			}
			if reader.bytes_read() > budget || Instant::now() > deadline {
				truncated = true;
				break 'files;
			}
		}
		budget = budget.saturating_sub(reader.bytes_read());
	}
	Ok(LogSearchResult { hits, truncated })
}

#[cfg(test)]
mod tests {
	use std::io::Write;

	use flate2::Compression;
	use flate2::write::GzEncoder;

	use super::{ViewOptions, search, view};
	use crate::logbook::files::list;
	use crate::logbook::level::LogLevel;

	const LOG: &str = "[10:00:00] [Server thread/INFO]: Starting\r\n[10:00:01] [Server thread/WARN]: Slow\n[10:00:02] [Server thread/ERROR]: Boom\njava.lang.Exception: x\n\tat a.B.c(B.java:1)\n[10:00:03] [Server thread/INFO]: Done\n";

	fn options(text: Option<&str>) -> ViewOptions {
		ViewOptions { text: text.map(str::to_owned), limit: 100, ..ViewOptions::default() }
	}

	fn write_logs() -> tempfile::TempDir {
		let dir = tempfile::tempdir().unwrap();
		std::fs::create_dir_all(dir.path().join("logs")).unwrap();
		std::fs::write(dir.path().join("logs/latest.log"), LOG).unwrap();
		let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
		encoder.write_all(b"[09:00:00] [Server thread/INFO]: Old boom\n").unwrap();
		std::fs::write(dir.path().join("logs/2024-01-01-1.log.gz"), encoder.finish().unwrap()).unwrap();
		dir
	}

	#[test]
	fn returns_the_last_page_by_default() {
		let dir = write_logs();
		let path = dir.path().join("logs/latest.log");
		let page = view(&path, &ViewOptions { limit: 2, ..ViewOptions::default() }).unwrap();
		assert_eq!((page.total, page.offset), (6, 4));
		assert_eq!(page.lines[0].number, 5);
		assert!(page.lines[1].text.ends_with("Done"));
		assert!(!page.lines[0].text.ends_with('\r'));
	}

	#[test]
	fn pages_by_offset() {
		let dir = write_logs();
		let path = dir.path().join("logs/latest.log");
		let page = view(&path, &ViewOptions { offset: Some(1), limit: 2, ..ViewOptions::default() }).unwrap();
		assert_eq!((page.total, page.offset, page.lines.len()), (6, 1, 2));
		assert_eq!(page.lines[0].number, 2);
	}

	#[test]
	fn filters_by_text_and_level() {
		let dir = write_logs();
		let path = dir.path().join("logs/latest.log");
		let page = view(&path, &options(Some("BOOM"))).unwrap();
		assert_eq!(page.lines.iter().map(|l| l.number).collect::<Vec<_>>(), [3]);
		let errors = view(&path, &ViewOptions { min_level: Some(LogLevel::Error), ..options(None) }).unwrap();
		assert_eq!(errors.lines.iter().map(|l| l.number).collect::<Vec<_>>(), [3, 4, 5]);
		let regex = view(&path, &ViewOptions { regex: true, ..options(Some(r"^\[10:00:0[01]\]")) }).unwrap();
		assert_eq!(regex.total, 2);
		assert!(view(&path, &ViewOptions { regex: true, ..options(Some("(")) }).is_err());
	}

	#[test]
	fn searches_every_log_including_archives() {
		let dir = write_logs();
		let files = list(dir.path());
		let result = search(dir.path(), &files, "boom", false, 10).unwrap();
		let mut found: Vec<_> = result.hits.iter().map(|hit| (hit.name.as_str(), hit.line)).collect();
		found.sort();
		assert_eq!(found, [("2024-01-01-1.log.gz", 1), ("latest.log", 3)]);
		assert!(!result.truncated);
		let capped = search(dir.path(), &files, "boom", false, 1).unwrap();
		assert_eq!((capped.hits.len(), capped.truncated), (1, true));
	}
}
