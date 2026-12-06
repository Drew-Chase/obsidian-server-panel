use std::path::Path;

use sha2::{Digest, Sha256};

pub const BOOTSTRAP_SCRIPTS: [&str; 3] = ["install.sh", "install.bat", "install.cmd"];

const DOWNLOAD_TOOLS: [&str; 7] = ["curl", "wget", "iwr", "invoke-webrequest", "certutil", "bitsadmin", "start-bitstransfer"];
const PROBE_MARKERS: [&str; 5] = ["command -v", "which ", "where ", "get-command", "exist "];
const LIST_LIMIT: usize = 50;
const COMMAND_CHARS: usize = 200;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ScriptScan {
	pub commands: Vec<String>,
	pub urls: Vec<String>,
	pub unpinned: bool,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
	hex::encode(Sha256::digest(bytes))
}

pub fn scripts_digest<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
	let mut entries: Vec<(&str, &str)> = entries.into_iter().collect();
	entries.sort_unstable();
	let mut hasher = Sha256::new();
	for (name, hash) in entries {
		hasher.update(format!("{name}\n{hash}\n").as_bytes());
	}
	hex::encode(hasher.finalize())
}

pub fn installed_scripts(dir: &Path) -> Vec<&'static str> {
	BOOTSTRAP_SCRIPTS.into_iter().filter(|name| dir.join(name).is_file()).collect()
}

pub fn directory_digest(dir: &Path) -> std::io::Result<Option<String>> {
	let names = installed_scripts(dir);
	if names.is_empty() {
		return Ok(None);
	}
	let hashes = names
		.iter()
		.map(|name| Ok((*name, sha256_hex(&std::fs::read(dir.join(name))?))))
		.collect::<std::io::Result<Vec<_>>>()?;
	Ok(Some(scripts_digest(hashes.iter().map(|(name, hash)| (*name, hash.as_str())))))
}

pub fn scan_script(text: &str) -> ScriptScan {
	let mut scan = ScriptScan::default();
	for line in text.lines().map(str::trim) {
		if line.is_empty() || is_comment(line) {
			continue;
		}
		if downloads(line) {
			push_limited(&mut scan.commands, line.chars().take(COMMAND_CHARS).collect());
		}
		for url in urls(line) {
			scan.unpinned |= url.contains("/latest/download/");
			push_limited(&mut scan.urls, url);
		}
	}
	scan
}

fn is_comment(line: &str) -> bool {
	line.starts_with('#') || line.starts_with("::") || line.get(..4).is_some_and(|head| head.eq_ignore_ascii_case("rem "))
}

fn downloads(line: &str) -> bool {
	let lower = line.to_ascii_lowercase();
	if PROBE_MARKERS.iter().any(|marker| lower.contains(marker)) {
		return false;
	}
	lower
		.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '.'))
		.map(|token| token.strip_suffix(".exe").unwrap_or(token))
		.any(|token| DOWNLOAD_TOOLS.contains(&token))
}

fn urls(line: &str) -> Vec<String> {
	let mut found = Vec::new();
	for scheme in ["https://", "http://"] {
		let mut rest = line;
		while let Some(start) = rest.find(scheme) {
			let tail = &rest[start..];
			let end = tail
				.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')' | '`' | '|' | ';' | '&'))
				.unwrap_or(tail.len());
			found.push(tail[..end].to_owned());
			rest = &tail[end..];
		}
	}
	found
}

fn push_limited(list: &mut Vec<String>, item: String) {
	if list.len() < LIST_LIMIT && !list.contains(&item) {
		list.push(item);
	}
}
