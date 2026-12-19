use obsidian_common::{CommonError, Result};
use yaml_edit::path::{PathError, YamlPath};
use yaml_edit::{AsYaml, Document, YamlFile};

/// Edits a YAML file in place, keeping its comments. An empty or missing file starts as an empty mapping.
pub(crate) fn edit(text: &str, file: &str, apply: impl FnOnce(&Editor) -> Result<()>) -> Result<String> {
	let parsed = if text.trim().is_empty() {
		None
	} else {
		Some(YamlFile::parse(text).to_result().map_err(|error| CommonError::Invalid(format!("{file} is not valid YAML: {error}")))?)
	};
	match parsed.as_ref().and_then(YamlFile::document) {
		Some(document) => {
			apply(&Editor { document, file })?;
			Ok(parsed.map(|parsed| parsed.to_string()).unwrap_or_default())
		}
		None => {
			let document = Document::new_mapping();
			apply(&Editor { document: document.clone(), file })?;
			Ok(format!("{text}{document}"))
		}
	}
}

pub(crate) struct Editor<'a> {
	document: Document,
	file: &'a str,
}

impl Editor<'_> {
	pub(crate) fn set(&self, path: &str, value: impl AsYaml) -> Result<()> {
		self.document.try_set_path(path, value).map_err(|error| self.failed(path, &error))
	}

	pub(crate) fn remove(&self, path: &str) -> Result<()> {
		match self.document.try_remove_path(path) {
			Ok(_) | Err(PathError::NotFound { .. }) => Ok(()),
			Err(error) => Err(self.failed(path, &error)),
		}
	}

	pub(crate) fn get(&self, path: &str) -> Option<String> {
		self.document.try_get_path(path).ok().map(|node| node.to_string().trim().to_owned())
	}

	fn failed(&self, path: &str, error: &PathError) -> CommonError {
		CommonError::Invalid(format!("cannot set {path} in {}: {error}", self.file))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn nested_keys_are_created_and_comments_kept() {
		let text = "# Spigot settings\nsettings:\n  # Use BungeeCord\n  bungeecord: false\n  debug: false\n";
		let edited = edit(text, "spigot.yml", |yaml| yaml.set("settings.bungeecord", true)).unwrap();
		assert!(edited.contains("# Use BungeeCord"));
		assert!(edited.contains("bungeecord: true"));
		assert!(edited.contains("debug: false"));
	}

	#[test]
	fn an_empty_file_becomes_a_mapping() {
		let edited = edit("", "paper-global.yml", |yaml| {
			yaml.set("proxies.velocity.enabled", true)?;
			yaml.set("proxies.velocity.secret", "abc")
		})
		.unwrap();
		let reread = edit(&edited, "paper-global.yml", |yaml| {
			assert_eq!(yaml.get("proxies.velocity.enabled").as_deref(), Some("true"));
			assert_eq!(yaml.get("proxies.velocity.secret").as_deref(), Some("abc"));
			Ok(())
		});
		assert!(reread.is_ok(), "{edited}");
	}

	#[test]
	fn removing_a_missing_key_is_not_an_error() {
		assert!(edit("a: 1\n", "x.yml", |yaml| yaml.remove("b.c")).is_ok());
	}
}
