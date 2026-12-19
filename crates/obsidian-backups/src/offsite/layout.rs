//! Object keys in the bucket:
//!
//! ```text
//! <prefix>/obsidian-backups.json                          encryption header, plain JSON
//! <prefix>/servers/<instance>-<created>/snapshots/<id>    encrypted, compressed manifest
//! <prefix>/servers/<instance>-<created>/chunks/<name>     encrypted chunk, named by a keyed hash
//! ```
//!
//! A server's folder carries its creation time, so a panel rebuilt with an empty database never shows another server's
//! backups under a reused id.

use obsidian_common::InstanceId;

const HEADER: &str = "obsidian-backups.json";
const PROBE: &str = "obsidian-connection-test";

#[derive(Debug, Clone)]
pub(crate) struct Layout {
	root: String,
}

impl Layout {
	pub fn new(prefix: &str) -> Self {
		let prefix = prefix.trim_matches('/');
		Self { root: if prefix.is_empty() { String::new() } else { format!("{prefix}/") } }
	}

	pub fn header(&self) -> String {
		format!("{}{HEADER}", self.root)
	}

	pub fn probe(&self) -> String {
		format!("{}{PROBE}", self.root)
	}

	pub fn server(&self, folder: &str) -> String {
		format!("{}servers/{folder}/", self.root)
	}

	pub fn snapshots(&self, folder: &str) -> String {
		format!("{}snapshots/", self.server(folder))
	}

	pub fn snapshot(&self, folder: &str, id: &str) -> String {
		format!("{}{id}", self.snapshots(folder))
	}

	pub fn chunks(&self, folder: &str) -> String {
		format!("{}chunks/", self.server(folder))
	}

	pub fn chunk(&self, folder: &str, name: &str) -> String {
		format!("{}{name}", self.chunks(folder))
	}
}

pub(crate) fn folder(instance: InstanceId, created_at: i64) -> String {
	format!("{instance}-{created_at}")
}

/// The last part of each key under `prefix`, skipping anything nested deeper.
pub(crate) fn names<'a>(keys: &'a [String], prefix: &'a str) -> impl Iterator<Item = &'a str> + 'a {
	keys.iter().filter_map(move |key| key.strip_prefix(prefix)).filter(|name| !name.is_empty() && !name.contains('/'))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn keys_sit_under_the_prefix() {
		let layout = Layout::new("/panel/");
		assert_eq!(layout.header(), "panel/obsidian-backups.json");
		assert_eq!(layout.snapshot("3-1700000000", "20260101-1"), "panel/servers/3-1700000000/snapshots/20260101-1");
		assert_eq!(Layout::new("").chunk("3-1", "ab"), "servers/3-1/chunks/ab");
	}

	#[test]
	fn names_skip_nested_keys() {
		let keys = vec!["p/a".to_owned(), "p/b/c".to_owned(), "q/d".to_owned()];
		assert_eq!(names(&keys, "p/").collect::<Vec<_>>(), vec!["a"]);
	}
}
