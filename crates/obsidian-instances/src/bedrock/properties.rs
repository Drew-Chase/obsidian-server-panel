//! Bedrock Dedicated Server reads `server.properties` as plain UTF-8 `key=value` lines with no escapes, and documents
//! every key in a comment under it. Edits change values in place, so those comments survive.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

use obsidian_common::Result;

const FILE: &str = "server.properties";

fn entry(line: &str) -> Option<(&str, &str)> {
	let trimmed = line.trim_start();
	if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
		return None;
	}
	let (key, value) = trimmed.split_once('=')?;
	Some((key.trim(), value.trim()))
}

pub fn parse(text: &str) -> BTreeMap<String, String> {
	text.lines().filter_map(entry).map(|(key, value)| (key.to_owned(), value.to_owned())).collect()
}

fn clean(value: &str) -> String {
	value.replace(['\r', '\n'], " ")
}

/// Rewrites `text` so it holds exactly `wanted`: known keys keep their line and comments, dropped keys lose their
/// line, and new keys are appended.
pub fn render(text: &str, wanted: &BTreeMap<String, String>) -> String {
	let mut seen: Vec<&str> = Vec::new();
	let mut out = String::with_capacity(text.len() + 64);
	for line in text.lines() {
		match entry(line) {
			Some((key, _)) if seen.contains(&key) => {}
			Some((key, _)) => {
				if let Some(value) = wanted.get(key) {
					out.push_str(&format!("{key}={}\n", clean(value)));
					seen.push(key);
				}
			}
			None => {
				out.push_str(line);
				out.push('\n');
			}
		}
	}
	for (key, value) in wanted.iter().filter(|(key, _)| !seen.contains(&key.as_str())) {
		out.push_str(&format!("{}={}\n", clean(key), clean(value)));
	}
	out
}

async fn read_text(dir: &Path) -> Result<String> {
	match tokio::fs::read(dir.join(FILE)).await {
		Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').to_owned()),
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(String::new()),
		Err(error) => Err(error.into()),
	}
}

pub async fn read(dir: &Path) -> Result<BTreeMap<String, String>> {
	Ok(parse(&read_text(dir).await?))
}

pub async fn write(dir: &Path, wanted: &BTreeMap<String, String>) -> Result<()> {
	let text = read_text(dir).await?;
	let rendered = render(&text, wanted);
	if rendered != text {
		tokio::fs::write(dir.join(FILE), rendered).await?;
	}
	Ok(())
}

/// Sets `changes` and leaves every other key as it is.
pub async fn update(dir: &Path, changes: &[(&str, String)]) -> Result<()> {
	let mut current = read(dir).await?;
	for (key, value) in changes {
		current.insert((*key).to_owned(), value.clone());
	}
	write(dir, &current).await
}

#[cfg(test)]
mod tests {
	use super::*;

	const SAMPLE: &str = "server-name=Dedicated Server\n# Used as the server name\n# Allowed values: Any string\n\ngamemode=survival\nserver-port=19132\n";

	#[test]
	fn comments_survive_an_edit() {
		let mut wanted = parse(SAMPLE);
		assert_eq!(wanted["server-name"], "Dedicated Server");
		wanted.insert("server-name".into(), "Café ⛏".into());
		wanted.insert("server-port".into(), "19140".into());
		wanted.insert("level-seed".into(), "42".into());
		wanted.remove("gamemode");
		let rendered = render(SAMPLE, &wanted);
		assert_eq!(
			rendered,
			"server-name=Café ⛏\n# Used as the server name\n# Allowed values: Any string\n\nserver-port=19140\nlevel-seed=42\n"
		);
		assert_eq!(parse(&rendered), wanted);
	}

	#[test]
	fn values_cannot_add_lines() {
		let wanted = BTreeMap::from([("motd".to_owned(), "a\nserver-port=1".to_owned())]);
		assert_eq!(parse(&render("", &wanted)).len(), 1);
	}
}
