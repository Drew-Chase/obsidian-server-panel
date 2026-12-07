use std::borrow::Cow;
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use obsidian_common::{CommonError, Result};
use regex::{Regex, RegexBuilder};
use walkdir::{DirEntry, WalkDir};

use crate::{is_server_properties, redact_server_properties_text};

pub const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;

const READ_BUDGET_BYTES: u64 = 256 * 1024 * 1024;
const TIME_BUDGET: Duration = Duration::from_secs(10);
const BINARY_PROBE_BYTES: usize = 8 * 1024;
const LINE_HITS_PER_FILE: usize = 10;
const SNIPPET_CONTEXT_BYTES: usize = 60;

#[derive(Debug, Clone, Copy)]
pub struct SearchOptions {
	pub subfolders: bool,
	pub contents: bool,
	pub limit: usize,
}

#[derive(Debug)]
pub struct SearchHit {
	pub path: String,
	pub name: String,
	pub is_dir: bool,
	pub line: Option<u32>,
	pub snippet: Option<String>,
}

#[derive(Debug)]
pub struct SearchOutcome {
	pub hits: Vec<SearchHit>,
	pub truncated: bool,
}

pub fn search(root: &Path, dir: &Path, needle: &str, options: SearchOptions) -> Result<SearchOutcome> {
	let pattern = RegexBuilder::new(&regex::escape(needle))
		.case_insensitive(true)
		.build()
		.map_err(|error| CommonError::Invalid(error.to_string()))?;
	let max_depth = if options.subfolders { usize::MAX } else { 1 };
	let walk = WalkDir::new(dir).follow_links(false).min_depth(1).max_depth(max_depth).sort_by_file_name();
	let mut scan = Scan {
		root,
		pattern,
		options,
		hits: Vec::new(),
		read: 0,
		truncated: false,
		deadline: Instant::now() + TIME_BUDGET,
	};
	for entry in walk {
		if scan.exhausted() {
			scan.truncated = true;
			break;
		}
		let Ok(entry) = entry else { continue };
		scan.visit(&entry);
	}
	Ok(SearchOutcome {
		hits: scan.hits,
		truncated: scan.truncated,
	})
}

struct Scan<'a> {
	root: &'a Path,
	pattern: Regex,
	options: SearchOptions,
	hits: Vec<SearchHit>,
	read: u64,
	truncated: bool,
	deadline: Instant,
}

impl Scan<'_> {
	fn exhausted(&self) -> bool {
		self.hits.len() >= self.options.limit || Instant::now() >= self.deadline
	}

	fn visit(&mut self, entry: &DirEntry) {
		let name = entry.file_name().to_string_lossy().into_owned();
		if self.pattern.is_match(&name) && !self.push(entry.path(), &name, entry.file_type().is_dir(), None, None) {
			return;
		}
		if self.options.contents && entry.file_type().is_file() {
			self.scan_contents(entry.path(), &name);
		}
	}

	fn scan_contents(&mut self, path: &Path, name: &str) {
		let Ok(metadata) = fs::symlink_metadata(path) else { return };
		if !metadata.is_file() || metadata.len() > MAX_TEXT_BYTES {
			return;
		}
		if self.read + metadata.len() > READ_BUDGET_BYTES {
			self.truncated = true;
			return;
		}
		let Ok(bytes) = fs::read(path) else { return };
		self.read += bytes.len() as u64;
		if is_binary(&bytes) {
			return;
		}
		let Ok(text) = std::str::from_utf8(&bytes) else { return };
		let text = if is_server_properties(path) {
			Cow::Owned(redact_server_properties_text(text))
		} else {
			Cow::Borrowed(text)
		};
		self.scan_lines(path, name, &text);
	}

	fn scan_lines(&mut self, path: &Path, name: &str, text: &str) {
		let mut found = 0;
		for (index, line) in text.lines().enumerate() {
			let Some(matched) = self.pattern.find(line) else { continue };
			let snippet = snippet(line, matched.range());
			let line_number = u32::try_from(index + 1).unwrap_or(u32::MAX);
			if !self.push(path, name, false, Some(line_number), Some(snippet)) {
				return;
			}
			found += 1;
			if found == LINE_HITS_PER_FILE {
				return;
			}
		}
	}

	fn push(&mut self, path: &Path, name: &str, is_dir: bool, line: Option<u32>, snippet: Option<String>) -> bool {
		if self.hits.len() >= self.options.limit {
			self.truncated = true;
			return false;
		}
		self.hits.push(SearchHit {
			path: relative_path(self.root, path),
			name: name.to_owned(),
			is_dir,
			line,
			snippet,
		});
		true
	}
}

fn is_binary(bytes: &[u8]) -> bool {
	bytes[..bytes.len().min(BINARY_PROBE_BYTES)].contains(&0)
}

fn snippet(line: &str, found: Range<usize>) -> String {
	let start = floor_boundary(line, found.start.saturating_sub(SNIPPET_CONTEXT_BYTES));
	let end = ceil_boundary(line, found.end.saturating_add(SNIPPET_CONTEXT_BYTES).min(line.len()));
	line[start..end].trim().to_owned()
}

fn floor_boundary(text: &str, mut index: usize) -> usize {
	while !text.is_char_boundary(index) {
		index -= 1;
	}
	index
}

fn ceil_boundary(text: &str, mut index: usize) -> usize {
	while !text.is_char_boundary(index) {
		index += 1;
	}
	index
}

fn relative_path(root: &Path, path: &Path) -> String {
	path.strip_prefix(root)
		.unwrap_or(path)
		.components()
		.map(|part| part.as_os_str().to_string_lossy())
		.collect::<Vec<_>>()
		.join("/")
}

#[cfg(test)]
mod tests {
	use std::fs;
	use std::path::Path;

	use super::{MAX_TEXT_BYTES, SearchOptions, SearchOutcome, search};

	fn options(subfolders: bool, contents: bool) -> SearchOptions {
		SearchOptions {
			subfolders,
			contents,
			limit: 200,
		}
	}

	fn write(root: &Path, relative: &str, bytes: &[u8]) {
		let path = root.join(relative);
		fs::create_dir_all(path.parent().unwrap()).unwrap();
		fs::write(path, bytes).unwrap();
	}

	fn paths(outcome: &SearchOutcome) -> Vec<&str> {
		outcome.hits.iter().map(|hit| hit.path.as_str()).collect()
	}

	#[test]
	fn names_only_match_the_folder_without_subfolders() {
		let root = tempfile::tempdir().unwrap();
		write(root.path(), "config/fabric.json", b"{}");
		write(root.path(), "fabric-api.jar", b"zip");
		let outcome = search(root.path(), root.path(), "fabric", options(false, false)).unwrap();
		assert_eq!(paths(&outcome), ["fabric-api.jar"]);
	}

	#[test]
	fn names_match_inside_subfolders_when_asked() {
		let root = tempfile::tempdir().unwrap();
		write(root.path(), "config/fabric.json", b"{}");
		write(root.path(), "fabric-api.jar", b"zip");
		let outcome = search(root.path(), root.path(), "FABRIC", options(true, false)).unwrap();
		assert_eq!(paths(&outcome), ["config/fabric.json", "fabric-api.jar"]);
	}

	#[test]
	fn contents_report_the_line_and_its_snippet() {
		let root = tempfile::tempdir().unwrap();
		write(root.path(), "config/notes.txt", b"first\nThe Nether Portal is here\nlast");
		let outcome = search(root.path(), root.path(), "nether portal", options(true, true)).unwrap();
		assert_eq!(paths(&outcome), ["config/notes.txt"]);
		assert_eq!(outcome.hits[0].line, Some(2));
		assert_eq!(outcome.hits[0].snippet.as_deref(), Some("The Nether Portal is here"));
	}

	#[test]
	fn binary_files_are_skipped() {
		let root = tempfile::tempdir().unwrap();
		write(root.path(), "world/level.dat", b"\x1f\x8b nether\x00portal");
		let outcome = search(root.path(), root.path(), "nether", options(true, true)).unwrap();
		assert!(outcome.hits.is_empty());
	}

	#[test]
	fn files_over_the_size_limit_are_not_read() {
		let root = tempfile::tempdir().unwrap();
		let mut big = vec![b'a'; MAX_TEXT_BYTES as usize];
		big.extend_from_slice(b"\nneedle\n");
		write(root.path(), "logs/latest.log", &big);
		let outcome = search(root.path(), root.path(), "needle", options(true, true)).unwrap();
		assert!(outcome.hits.is_empty());
	}

	#[test]
	fn the_rcon_password_never_appears_in_a_hit() {
		let root = tempfile::tempdir().unwrap();
		write(
			root.path(),
			"server.properties",
			b"enable-rcon=true\nrcon.password=hunter2-secret\nrcon.port=25575\n",
		);
		let outcome = search(root.path(), root.path(), "rcon", options(false, true)).unwrap();
		assert!(!outcome.hits.is_empty());
		assert!(outcome.hits.iter().all(|hit| !hit.snippet.as_deref().unwrap_or_default().contains("hunter2")));
		assert!(search(root.path(), root.path(), "hunter2", options(false, true)).unwrap().hits.is_empty());
	}

	#[cfg(unix)]
	#[test]
	fn symlinks_are_listed_but_never_read() {
		let outside = tempfile::tempdir().unwrap();
		fs::write(outside.path().join("secret.txt"), "classified phrase\n").unwrap();
		let root = tempfile::tempdir().unwrap();
		std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.path().join("link.txt")).unwrap();
		let contents = search(root.path(), root.path(), "classified", options(true, true)).unwrap();
		assert!(contents.hits.is_empty());
		let names = search(root.path(), root.path(), "link", options(true, true)).unwrap();
		assert_eq!(paths(&names), ["link.txt"]);
	}

	#[test]
	fn stops_at_the_limit_and_reports_it() {
		let root = tempfile::tempdir().unwrap();
		for index in 0..5 {
			write(root.path(), &format!("note{index}.txt"), b"x");
		}
		let limited = SearchOptions {
			subfolders: false,
			contents: false,
			limit: 3,
		};
		let outcome = search(root.path(), root.path(), "note", limited).unwrap();
		assert_eq!(outcome.hits.len(), 3);
		assert!(outcome.truncated);
	}

	#[test]
	fn snippets_cut_on_character_boundaries() {
		let root = tempfile::tempdir().unwrap();
		let line = format!("{} target {}", "é".repeat(80), "ñ".repeat(80));
		write(root.path(), "unicode.txt", line.as_bytes());
		let outcome = search(root.path(), root.path(), "target", options(false, true)).unwrap();
		assert!(outcome.hits[0].snippet.as_deref().unwrap_or_default().contains("target"));
	}
}
