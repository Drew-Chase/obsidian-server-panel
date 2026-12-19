//! What a clone or a template leaves behind, as `.gitignore` lines anchored at the server folder.

use std::collections::BTreeSet;

/// Runtime state and panel bookkeeping that belongs to the original server: logs, crash reports, staged content
/// updates, kept database dumps and the hosted resource packs, and the panel's temporary world folders.
const RUNTIME: [&str; 5] = ["/.obsidian/", "/.obsidian-world-*/", "/logs/", "/crash-reports/", "/hs_err_pid*.log"];
/// Who may join and who is an operator is decided per server, so a template made for others never hands them out.
const PLAYER_LISTS: [&str; 5] = ["/ops.json", "/whitelist.json", "/banned-players.json", "/banned-ips.json", "/usercache.json"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyKind {
	Clone,
	Template,
}

pub fn excludes(kind: CopyKind, world_folders: &BTreeSet<String>, include_world: bool) -> Vec<String> {
	let mut lines: Vec<String> = RUNTIME.iter().map(|line| (*line).to_owned()).collect();
	if kind == CopyKind::Template {
		lines.extend(PLAYER_LISTS.iter().map(|line| (*line).to_owned()));
	}
	if !include_world {
		lines.extend(world_folders.iter().map(|folder| format!("/{}/", escape(folder))));
	}
	lines
}

fn escape(folder: &str) -> String {
	let mut escaped = String::with_capacity(folder.len());
	for (index, ch) in folder.chars().enumerate() {
		if matches!(ch, '*' | '?' | '[' | ']' | '\\') || (index == 0 && matches!(ch, '!' | '#')) {
			escaped.push('\\');
		}
		escaped.push(ch);
	}
	if escaped.ends_with(' ') {
		escaped.insert(escaped.len() - 1, '\\');
	}
	escaped
}

#[cfg(test)]
mod tests {
	use std::path::Path;

	use obsidian_backups::excludes_matcher;

	use super::*;

	fn ignored(lines: &[String], path: &str, dir: bool) -> bool {
		let root = Path::new("/srv");
		excludes_matcher(root, lines).unwrap().matched_path_or_any_parents(root.join(path), dir).is_ignore()
	}

	#[test]
	fn worlds_stay_behind_only_when_asked() {
		let worlds = BTreeSet::from(["world".to_owned(), "world_nether".to_owned()]);
		let without = excludes(CopyKind::Clone, &worlds, false);
		assert!(ignored(&without, "world/region/r.0.0.mca", false));
		assert!(ignored(&without, "world_nether", true));
		assert!(!ignored(&without, "config/world/settings.toml", false), "only top-level folders are worlds");
		let with = excludes(CopyKind::Clone, &worlds, true);
		assert!(!ignored(&with, "world/level.dat", false));
	}

	#[test]
	fn runtime_state_never_travels_and_player_lists_stay_out_of_templates() {
		let none = BTreeSet::new();
		let clone = excludes(CopyKind::Clone, &none, true);
		for path in [".obsidian/databases/main.sql", "logs/latest.log", "crash-reports/x.txt", "hs_err_pid42.log"] {
			assert!(ignored(&clone, path, false), "{path}");
		}
		assert!(ignored(&clone, "world/session.lock", false));
		assert!(!ignored(&clone, "mods/.obsidian/keep.txt", false), "only the server's own folder is skipped");
		assert!(!ignored(&clone, "ops.json", false), "a clone keeps its operators");
		let template = excludes(CopyKind::Template, &none, true);
		assert!(ignored(&template, "ops.json", false) && ignored(&template, "usercache.json", false));
		assert!(!ignored(&template, "server.properties", false));
	}

	#[test]
	fn folder_names_are_matched_literally() {
		let odd = BTreeSet::from(["[old] *world*".to_owned(), "#saves".to_owned(), "!x".to_owned()]);
		let lines = excludes(CopyKind::Clone, &odd, false);
		assert!(ignored(&lines, "[old] *world*/level.dat", false));
		assert!(ignored(&lines, "#saves/level.dat", false));
		assert!(ignored(&lines, "!x/level.dat", false));
		assert!(!ignored(&lines, "o new world/level.dat", false));
	}
}
