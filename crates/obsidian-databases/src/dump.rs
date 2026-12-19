//! SQL dumps kept in the server folder, so instance backups carry the databases and a restore can bring them back.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result};
use tempfile::TempPath;
use tokio::process::Command;

use crate::databases::host_of;
use crate::manager::DatabaseManager;
use crate::store::{self, DatabaseRow, HostRow};

const DUMP_TOOLS: [&str; 2] = ["mariadb-dump", "mysqldump"];
const CLIENT_TOOLS: [&str; 2] = ["mariadb", "mysql"];
const CONNECT_TIMEOUT: &str = "--connect-timeout=10";
const EXTENSION: &str = "sql";
const PARTIAL_SUFFIX: &str = ".partial";

pub fn available() -> bool {
	find_tool(&DUMP_TOOLS).is_some()
}

pub fn dump_dir(instance_dir: &Path) -> PathBuf {
	instance_dir.join(".obsidian").join("databases")
}

fn dump_file(dir: &Path, database: &str) -> PathBuf {
	dir.join(format!("{database}.{EXTENSION}"))
}

pub fn dumped_at(dir: &Path, database: &str) -> Option<DateTime<Utc>> {
	std::fs::metadata(dump_file(dir, database)).and_then(|meta| meta.modified()).ok().map(DateTime::from)
}

fn find_tool(names: &[&str]) -> Option<PathBuf> {
	let path = std::env::var_os("PATH")?;
	std::env::split_paths(&path).find_map(|dir| {
		names.iter().find_map(|name| {
			let candidate = dir.join(name).with_extension(std::env::consts::EXE_EXTENSION);
			candidate.is_file().then_some(candidate)
		})
	})
}

impl DatabaseManager {
	/// Dumps every database of a server into its folder ahead of a backup. A database that can't be dumped doesn't stop
	/// the backup; the returned lines say which ones were left out and why.
	pub async fn dump_all(&self, instance: InstanceId) -> Result<Vec<String>> {
		let rows = store::databases(self.pool(), instance).await?;
		let instance_dir = self.instance_dir(instance);
		if rows.is_empty() && !dump_dir(&instance_dir).exists() {
			return Ok(Vec::new());
		}
		let dir = real_dump_dir(&instance_dir).await?;
		remove_stale(&dir, &rows).await;
		if rows.is_empty() {
			return Ok(Vec::new());
		}
		let Some(tool) = find_tool(&DUMP_TOOLS) else {
			return Ok(vec!["mariadb-dump or mysqldump is not installed, so the databases are not in this backup".into()]);
		};
		let hosts = store::hosts(self.pool()).await?;
		let mut skipped = Vec::new();
		for row in &rows {
			let outcome = match host_of(&hosts, row.host_id) {
				Ok(host) => self.dump_one(&tool, host, row, &dir).await,
				Err(error) => Err(error),
			};
			if let Err(error) = outcome {
				skipped.push(format!("{}: {error}", row.name));
			}
		}
		Ok(skipped)
	}

	/// The tool writes into a file created fresh for it, so a link planted under the dump's name is replaced, never
	/// followed.
	async fn dump_one(&self, tool: &Path, host: &HostRow, row: &DatabaseRow, dir: &Path) -> Result<()> {
		let partial = tempfile::Builder::new().prefix(".").suffix(PARTIAL_SUFFIX).tempfile_in(dir)?.into_temp_path();
		let result_file = format!("--result-file={}", partial.display());
		let args = [CONNECT_TIMEOUT, "--single-transaction", "--no-tablespaces", "--skip-dump-date", &result_file, &row.name];
		let admin = self.unseal(&host.password)?;
		run(tool, &defaults_file(host, &host.username, &admin)?, &args, None).await?;
		partial.persist(dump_file(dir, &row.name)).map_err(|error| error.error)?;
		Ok(())
	}

	/// Loads the dump in the server folder back into the database, replacing the tables it contains. Anyone who can
	/// write files can change the dump, so it runs as the database's own account, with the client's local commands
	/// and file uploads switched off.
	pub async fn import(&self, instance: InstanceId, id: i64) -> Result<()> {
		let row = store::database(self.pool(), instance, id).await?;
		let file = dump_file(&dump_dir(&self.instance_dir(instance)), &row.name);
		let missing = || CommonError::NotFound(format!("there is no dump of {}; restore a backup that has one first", row.name));
		let regular = tokio::fs::symlink_metadata(&file).await.is_ok_and(|meta| meta.file_type().is_file());
		if !regular {
			return Err(missing());
		}
		let dump = std::fs::File::open(&file).map_err(|_| missing())?;
		let tool = find_tool(&CLIENT_TOOLS)
			.ok_or_else(|| CommonError::Conflict("install the mariadb or mysql client to import dumps".into()))?;
		let host = store::host(self.pool(), row.host_id).await?;
		let password = self.unseal(&row.password)?;
		let database = format!("--database={}", row.name);
		let args = [CONNECT_TIMEOUT, "--binary-mode", "--local-infile=0", &database];
		run(&tool, &defaults_file(&host, &row.username, &password)?, &args, Some(dump)).await
	}
}

/// Passwords reach the tools in a private file, never on the command line where other users could read them.
fn defaults_file(host: &HostRow, user: &str, password: &str) -> Result<TempPath> {
	let mut file = tempfile::Builder::new().prefix("obsidian-db-").suffix(".cnf").tempfile()?;
	write!(
		file,
		"[client]\nprotocol=tcp\nhost={}\nport={}\nuser={}\npassword={}\n",
		option_value(&host.host),
		host.port(),
		option_value(user),
		option_value(password)
	)?;
	file.flush()?;
	Ok(file.into_temp_path())
}

/// Quoted, because an option file reads an unquoted `#` as the start of a comment and a line break as a new option.
fn option_value(value: &str) -> String {
	let mut quoted = String::with_capacity(value.len() + 2);
	quoted.push('"');
	for character in value.chars() {
		match character {
			'\\' => quoted.push_str("\\\\"),
			'"' => quoted.push_str("\\\""),
			'\n' => quoted.push_str("\\n"),
			'\r' => quoted.push_str("\\r"),
			'\t' => quoted.push_str("\\t"),
			other => quoted.push(other),
		}
	}
	quoted.push('"');
	quoted
}

/// Creates `.obsidian/databases` as real directories, refusing links that would send dumps elsewhere.
async fn real_dump_dir(instance_dir: &Path) -> Result<PathBuf> {
	let mut dir = instance_dir.to_path_buf();
	for part in [".obsidian", "databases"] {
		dir.push(part);
		match tokio::fs::symlink_metadata(&dir).await {
			Ok(meta) if meta.file_type().is_dir() => {}
			Ok(_) => return Err(CommonError::Conflict(format!("{} is not a folder", dir.display()))),
			Err(error) if error.kind() == std::io::ErrorKind::NotFound => tokio::fs::create_dir(&dir).await?,
			Err(error) => return Err(error.into()),
		}
	}
	Ok(dir)
}

async fn run(tool: &Path, defaults: &TempPath, args: &[&str], stdin: Option<std::fs::File>) -> Result<()> {
	let mut command = Command::new(tool);
	command
		.arg(format!("--defaults-extra-file={}", defaults.display()))
		.args(args)
		.stdin(stdin.map_or_else(Stdio::null, Stdio::from))
		.stdout(Stdio::null())
		.stderr(Stdio::piped())
		.kill_on_drop(true);
	#[cfg(windows)]
	{
		const CREATE_NO_WINDOW: u32 = 0x0800_0000;
		command.creation_flags(CREATE_NO_WINDOW);
	}
	let output = command.output().await?;
	if output.status.success() {
		return Ok(());
	}
	let stderr = String::from_utf8_lossy(&output.stderr);
	let reason = stderr.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("failed").trim();
	let name = tool.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
	Err(CommonError::Unavailable(format!("{name}: {reason}")))
}

async fn remove_stale(dir: &Path, rows: &[DatabaseRow]) {
	let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return };
	while let Ok(Some(entry)) = entries.next_entry().await {
		let path = entry.path();
		let current = path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| rows.iter().any(|row| row.name == stem));
		let ours = path.extension().is_some_and(|extension| extension == EXTENSION || extension == PARTIAL_SUFFIX.trim_start_matches('.'));
		if ours && !current {
			let _ = tokio::fs::remove_file(&path).await;
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn dumps_live_in_the_hidden_panel_folder() {
		let dir = dump_dir(Path::new("/srv/1"));
		assert_eq!(dir, Path::new("/srv/1").join(".obsidian").join("databases"));
		assert_eq!(dump_file(&dir, "s1_x"), dir.join("s1_x.sql"));
	}

	#[test]
	fn option_values_keep_comment_and_quote_characters() {
		assert_eq!(option_value("pa#ss"), r#""pa#ss""#);
		assert_eq!(option_value(r#"a"b\c"#), r#""a\"b\\c""#);
		assert_eq!(option_value("x\n[client]"), r#""x\n[client]""#);
	}

	fn row(name: &str) -> DatabaseRow {
		DatabaseRow {
			id: 1,
			instance_id: 1,
			host_id: 1,
			name: name.into(),
			username: "u".into(),
			password: String::new(),
			remote: "%".into(),
			created_at: 0,
		}
	}

	#[tokio::test]
	async fn stale_dumps_and_leftover_partials_are_removed() {
		let root = tempfile::tempdir().unwrap();
		let dir = real_dump_dir(root.path()).await.unwrap();
		for name in ["s1_kept.sql", "s1_gone.sql", ".abc.partial", "notes.txt"] {
			std::fs::write(dir.join(name), "x").unwrap();
		}
		remove_stale(&dir, &[row("s1_kept")]).await;
		let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().file_name()).collect();
		left.sort();
		assert_eq!(left, ["notes.txt", "s1_kept.sql"]);
	}

	#[cfg(unix)]
	#[tokio::test]
	async fn a_linked_dump_folder_is_refused() {
		let root = tempfile::tempdir().unwrap();
		let elsewhere = tempfile::tempdir().unwrap();
		std::os::unix::fs::symlink(elsewhere.path(), root.path().join(".obsidian")).unwrap();
		assert!(matches!(real_dump_dir(root.path()).await, Err(CommonError::Conflict(_))));
	}
}
