use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use chrono::{DateTime, NaiveDateTime, Utc};
use obsidian_common::{CommonError, Paths, Result, Unfinished, ensure_room_above};
use serde::Serialize;
use sqlx::ConnectOptions;
use sqlx::sqlite::SqliteConnectOptions;

const COPIES_DIR: &str = "database-copies";
const STAGED_EXT: &str = "db.restore";
const NAME_TIME: &str = "%Y%m%d-%H%M%S";
const NAME_EXT: &str = ".db";
/// The database matters more than the world-saving reserve, but it must not take the last bytes either.
const WRITE_FLOOR: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, strum::Display, strum::EnumString)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
pub enum CopyKind {
	Daily,
	Manual,
	BeforeUpdate,
	BeforeRestore,
}

impl CopyKind {
	fn keep(self) -> usize {
		match self {
			Self::Daily => 7,
			Self::Manual => 5,
			Self::BeforeUpdate | Self::BeforeRestore => 3,
		}
	}
}

#[derive(Debug, Clone, Serialize)]
pub struct DatabaseCopy {
	pub name: String,
	pub kind: CopyKind,
	pub created_at: DateTime<Utc>,
	pub size: u64,
}

/// The older versions of the database kept beside it. They hold password hashes, so only the panel's user may read them.
#[derive(Debug, Clone)]
pub struct Copies {
	dir: PathBuf,
	staged: PathBuf,
}

impl Copies {
	pub fn new(paths: &Paths) -> Result<Self> {
		let dir = paths.data_dir().join(COPIES_DIR);
		std::fs::create_dir_all(&dir)?;
		restrict(&dir, 0o700)?;
		Ok(Self { dir, staged: paths.database_file().with_extension(STAGED_EXT) })
	}

	pub fn dir(&self) -> &Path {
		&self.dir
	}

	/// Newest first.
	pub fn list(&self) -> Result<Vec<DatabaseCopy>> {
		let mut copies = Vec::new();
		for entry in std::fs::read_dir(&self.dir)? {
			let entry = entry?;
			let name = entry.file_name().to_string_lossy().into_owned();
			if let Some((kind, created_at)) = parse_name(&name) {
				copies.push(DatabaseCopy { name, kind, created_at, size: entry.metadata()?.len() });
			}
		}
		copies.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.name.cmp(&a.name)));
		Ok(copies)
	}

	pub fn path(&self, name: &str) -> Result<PathBuf> {
		let path = self.dir.join(name);
		if parse_name(name).is_some() && path.is_file() {
			Ok(path)
		} else {
			Err(CommonError::NotFound("database copy".into()))
		}
	}

	pub fn newest(&self, kind: CopyKind) -> Result<Option<DatabaseCopy>> {
		Ok(self.list()?.into_iter().find(|copy| copy.kind == kind))
	}

	pub(crate) async fn add(&self, kind: CopyKind, image: &[u8]) -> Result<DatabaseCopy> {
		let created_at = Utc::now();
		let name = format!("{kind}-{}{NAME_EXT}", created_at.format(NAME_TIME));
		write_private(&self.dir.join(&name), image).await?;
		for old in self.list()?.iter().filter(|copy| copy.kind == kind).skip(kind.keep()) {
			std::fs::remove_file(self.dir.join(&old.name))?;
		}
		Ok(DatabaseCopy { name, kind, created_at, size: image.len() as u64 })
	}

	/// Checks `source` and puts it in line. The database is replaced the next time the panel starts.
	pub async fn stage(&self, source: &Path) -> Result<()> {
		check(source).await?.map_err(|reason| CommonError::Invalid(format!("this file can't be restored: {reason}")))?;
		write_private(&self.staged, &tokio::fs::read(source).await?).await
	}

	/// Saves the database file `source` outside the panel's own copies.
	pub async fn export(&self, source: &Path, target: &Path) -> Result<()> {
		check(source).await?.map_err(|reason| CommonError::Invalid(format!("the database is damaged: {reason}")))?;
		write_private(target, &tokio::fs::read(source).await?).await
	}

	pub fn staged(&self) -> Option<&Path> {
		self.staged.is_file().then_some(self.staged.as_path())
	}

	pub fn unstage(&self) -> Result<()> {
		match std::fs::remove_file(&self.staged) {
			Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
			_ => Ok(()),
		}
	}
}

fn parse_name(name: &str) -> Option<(CopyKind, DateTime<Utc>)> {
	let stem = name.strip_suffix(NAME_EXT)?;
	let split = stem.len().checked_sub("YYYYMMDD-HHMMSS".len())?;
	let (kind, time) = (stem.get(..split)?.strip_suffix('-')?, stem.get(split..)?);
	let time = NaiveDateTime::parse_from_str(time, NAME_TIME).ok()?;
	Some((CopyKind::from_str(kind).ok()?, time.and_utc()))
}

/// The outer error means the file could not be read at all, which says nothing about its contents. The inner one explains
/// why the contents are unusable.
pub(crate) async fn check(file: &Path) -> Result<std::result::Result<(), String>> {
	File::open(file)?;
	Ok(inspect(file).await.map_err(|error| error.to_string()).and_then(|report| {
		if report == "ok" { Ok(()) } else { Err(report) }
	}))
}

async fn inspect(file: &Path) -> sqlx::Result<String> {
	let mut connection = SqliteConnectOptions::new().filename(file).read_only(true).connect().await?;
	let report = sqlx::query_scalar("PRAGMA integrity_check(1)").fetch_one(&mut connection).await?;
	// An empty file is a valid database to SQLite, but never one that the panel wrote.
	let _: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations").fetch_one(&mut connection).await?;
	Ok(report)
}

/// Replaces `target` in one step with a file that only the panel's user can read.
pub(crate) async fn write_private(target: &Path, bytes: &[u8]) -> Result<()> {
	ensure_room_above(target, bytes.len() as u64, WRITE_FLOOR, "saving the database")?;
	let mut name = target.as_os_str().to_owned();
	name.push(".tmp");
	let (target, bytes) = (target.to_path_buf(), bytes.to_vec());
	tokio::task::spawn_blocking(move || {
		let partial = Unfinished::new(name);
		let mut out = create_private(partial.path())?;
		out.write_all(&bytes)?;
		out.sync_all()?;
		drop(out);
		std::fs::rename(partial.path(), &target)?;
		Ok(())
	})
	.await
	.map_err(|error| CommonError::Other(error.to_string()))?
}

fn create_private(path: &Path) -> std::io::Result<File> {
	let mut options = File::options();
	options.create(true).truncate(true).write(true);
	#[cfg(unix)]
	std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
	let file = options.open(path)?;
	restrict(path, 0o600)?;
	Ok(file)
}

#[cfg(unix)]
pub(crate) fn restrict(path: &Path, mode: u32) -> std::io::Result<()> {
	use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
	std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
	// A command run as root must not leave files that the panel's own user can't open.
	if let Some(parent) = path.parent().filter(|parent| !parent.as_os_str().is_empty()) {
		let (file, folder) = (path.metadata()?, parent.metadata()?);
		if file.uid() == 0 && folder.uid() != 0 {
			chown(path, Some(folder.uid()), Some(folder.gid()))?;
		}
	}
	Ok(())
}

#[cfg(not(unix))]
pub(crate) fn restrict(_path: &Path, _mode: u32) -> std::io::Result<()> {
	Ok(())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_names_the_panel_writes_are_accepted() {
		assert!(matches!(parse_name("before-update-20261216-040000.db"), Some((CopyKind::BeforeUpdate, _))));
		assert!(parse_name("../daily-20261216-040000.db").is_none());
		assert!(parse_name("daily-20261316-040000.db").is_none());
		assert!(parse_name("é.db").is_none());
	}
}
