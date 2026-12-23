use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use obsidian_common::{CommonError, Result};
use serde::Serialize;
use utoipa::ToSchema;

const LOG_DIRECTORY: &str = "logs";
const CRASH_DIRECTORY: &str = "crash-reports";
const JVM_CRASH_PREFIX: &str = "hs_err_pid";
/// Minecraft before 1.7 has no `logs` folder: it writes `server.log`, and FML its own files, beside the jar.
const LEGACY_LOG: &str = "server.log";
const LEGACY_FML_PREFIX: &str = "ForgeModLoader-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
	Log,
	Crash,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LogFile {
	/// Path relative to the instance root, using `/`.
	pub path: String,
	pub name: String,
	pub kind: LogKind,
	pub size: u64,
	/// Seconds since the Unix epoch.
	pub modified: i64,
	/// True for `.gz` files, which the panel unpacks while reading.
	pub compressed: bool,
}

fn kind_of(folder: Option<&str>, name: &str) -> Option<LogKind> {
	let extension = Path::new(name).extension().and_then(|ext| ext.to_str())?.to_ascii_lowercase();
	match folder {
		Some(CRASH_DIRECTORY) => (extension == "txt").then_some(LogKind::Crash),
		Some(LOG_DIRECTORY) => matches!(extension.as_str(), "log" | "gz" | "txt").then_some(LogKind::Log),
		None if extension != "log" => None,
		None if name.starts_with(JVM_CRASH_PREFIX) => Some(LogKind::Crash),
		None => (name == LEGACY_LOG || name.starts_with(LEGACY_FML_PREFIX)).then_some(LogKind::Log),
		Some(_) => None,
	}
}

fn describe(path: String, name: &str, kind: LogKind, metadata: &fs::Metadata) -> LogFile {
	LogFile {
		path,
		name: name.to_owned(),
		kind,
		size: metadata.len(),
		modified: metadata
			.modified()
			.ok()
			.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
			.map_or(0, |duration| duration.as_secs() as i64),
		compressed: name.to_ascii_lowercase().ends_with(".gz"),
	}
}

/// A linked `logs` or `crash-reports` folder could point outside the instance, so only real folders count.
fn real_folder(path: &Path) -> bool {
	fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

fn scan(root: &Path, folder: Option<&str>, files: &mut Vec<LogFile>) {
	let directory = folder.map_or_else(|| root.to_path_buf(), |name| root.join(name));
	if folder.is_some() && !real_folder(&directory) {
		return;
	}
	let Ok(entries) = fs::read_dir(directory) else { return };
	for entry in entries.flatten() {
		let Ok(metadata) = fs::symlink_metadata(entry.path()) else { continue };
		let name = entry.file_name().to_string_lossy().into_owned();
		if !metadata.is_file() {
			continue;
		}
		let Some(kind) = kind_of(folder, &name) else { continue };
		let path = folder.map_or_else(|| name.clone(), |folder| format!("{folder}/{name}"));
		files.push(describe(path, &name, kind, &metadata));
	}
}

pub fn list(root: &Path) -> Vec<LogFile> {
	let mut files = Vec::new();
	scan(root, Some(LOG_DIRECTORY), &mut files);
	scan(root, Some(CRASH_DIRECTORY), &mut files);
	scan(root, None, &mut files);
	files.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
	files
}

/// Maps an instance-relative path to a log file, refusing anything outside the known log locations.
pub fn resolve(root: &Path, relative: &str) -> Result<(PathBuf, LogKind)> {
	let invalid = || CommonError::Invalid("not a log file".into());
	let parts: Vec<&str> = relative.trim_matches('/').split('/').collect();
	let (folder, name) = match parts.as_slice() {
		[name] => (None, *name),
		[folder, name] => (Some(*folder), *name),
		_ => return Err(invalid()),
	};
	if name.is_empty() || name == ".." || name.contains(['\\', '\0']) || folder.is_some_and(|f| f.contains(['\\', '\0'])) {
		return Err(invalid());
	}
	let kind = kind_of(folder, name).ok_or_else(invalid)?;
	if let Some(folder) = folder
		&& !real_folder(&root.join(folder))
	{
		return Err(invalid());
	}
	let path = folder.map_or_else(|| root.join(name), |folder| root.join(folder).join(name));
	let metadata = fs::symlink_metadata(&path)
		.map_err(|error| if error.kind() == std::io::ErrorKind::NotFound { CommonError::NotFound("log file does not exist".into()) } else { error.into() })?;
	if !metadata.is_file() {
		return Err(invalid());
	}
	Ok((path, kind))
}

#[cfg(test)]
mod tests {
	use super::{LogKind, list, resolve};

	fn instance() -> tempfile::TempDir {
		let dir = tempfile::tempdir().unwrap();
		std::fs::create_dir_all(dir.path().join("logs")).unwrap();
		std::fs::create_dir_all(dir.path().join("crash-reports")).unwrap();
		std::fs::write(dir.path().join("logs/latest.log"), "x").unwrap();
		std::fs::write(dir.path().join("logs/2024-01-01-1.log.gz"), "x").unwrap();
		std::fs::write(dir.path().join("logs/readme.png"), "x").unwrap();
		std::fs::write(dir.path().join("crash-reports/crash-1.txt"), "x").unwrap();
		std::fs::write(dir.path().join("hs_err_pid42.log"), "x").unwrap();
		std::fs::write(dir.path().join("server.properties"), "x").unwrap();
		dir
	}

	#[test]
	fn lists_only_logs_and_crash_reports() {
		let dir = instance();
		let mut paths: Vec<_> = list(dir.path()).into_iter().map(|file| file.path).collect();
		paths.sort();
		assert_eq!(paths, ["crash-reports/crash-1.txt", "hs_err_pid42.log", "logs/2024-01-01-1.log.gz", "logs/latest.log"]);
		let archive = list(dir.path()).into_iter().find(|file| file.compressed).unwrap();
		assert_eq!(archive.kind, LogKind::Log);
	}

	#[test]
	fn servers_before_1_7_keep_their_logs_beside_the_jar() {
		let dir = instance();
		for name in ["server.log", "ForgeModLoader-server-0.log", "ForgeModLoader-server-0.log.lck", "notes.log"] {
			std::fs::write(dir.path().join(name), "x").unwrap();
		}
		assert_eq!(resolve(dir.path(), "server.log").unwrap().1, LogKind::Log);
		assert_eq!(resolve(dir.path(), "ForgeModLoader-server-0.log").unwrap().1, LogKind::Log);
		assert!(resolve(dir.path(), "ForgeModLoader-server-0.log.lck").is_err());
		assert!(resolve(dir.path(), "notes.log").is_err());
	}

	#[test]
	fn resolve_refuses_other_files_and_traversal() {
		let dir = instance();
		assert_eq!(resolve(dir.path(), "crash-reports/crash-1.txt").unwrap().1, LogKind::Crash);
		for bad in ["server.properties", "logs/readme.png", "../etc/passwd", "logs/../server.properties", "logs/sub/x.log", "world/latest.log", ""] {
			assert!(resolve(dir.path(), bad).is_err(), "{bad}");
		}
		assert!(matches!(resolve(dir.path(), "logs/missing.log"), Err(obsidian_common::CommonError::NotFound(_))));
	}

	#[cfg(unix)]
	#[test]
	fn resolve_refuses_symlinks() {
		let dir = instance();
		std::os::unix::fs::symlink(dir.path().join("server.properties"), dir.path().join("logs/link.log")).unwrap();
		assert!(resolve(dir.path(), "logs/link.log").is_err());
	}

	#[cfg(unix)]
	#[test]
	fn linked_log_folders_are_ignored() {
		let dir = instance();
		let outside = tempfile::tempdir().unwrap();
		std::fs::write(outside.path().join("secret.log"), "x").unwrap();
		std::fs::remove_dir_all(dir.path().join("crash-reports")).unwrap();
		std::os::unix::fs::symlink(outside.path(), dir.path().join("crash-reports")).unwrap();
		std::fs::write(outside.path().join("crash-2.txt"), "x").unwrap();
		assert!(list(dir.path()).iter().all(|file| file.kind != LogKind::Crash || file.path.starts_with("hs_err")));
		assert!(resolve(dir.path(), "crash-reports/crash-2.txt").is_err());
	}
}
