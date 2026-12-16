use std::path::{Path, PathBuf};

use chrono::Utc;
use obsidian_common::{CommonError, Result};

use crate::copies::{Copies, CopyKind, check, restrict, write_private};

/// What happened to the database file before it was loaded.
#[derive(Debug, Clone, Default)]
pub struct Preparation {
	pub recovery: Option<Recovery>,
	/// The contents are older than the last run, so sign-ins that ended since must not come back.
	pub rewound: bool,
}

#[derive(Debug, Clone)]
pub struct Recovery {
	/// The copy that replaced the damaged database.
	pub copy: String,
	/// Where the damaged file was moved.
	pub damaged: PathBuf,
}

pub(crate) async fn prepare(file: &Path, copies: &Copies) -> Result<Preparation> {
	let restored = apply_staged(file, copies).await?;
	if !file.exists() {
		if let Some(copy) = copies.list()?.first() {
			tracing::warn!(
				"there is no database, so the panel starts empty. To bring the last copy back, run: obsidian database restore {}",
				copy.name
			);
		}
		return Ok(Preparation::default());
	}
	restrict(file, 0o600)?;
	match check(file).await? {
		Ok(()) => Ok(Preparation { recovery: None, rewound: restored }),
		Err(reason) => recover(file, copies, &reason).await.map(|recovery| Preparation { recovery: Some(recovery), rewound: true }),
	}
}

async fn apply_staged(file: &Path, copies: &Copies) -> Result<bool> {
	let Some(staged) = copies.staged() else { return Ok(false) };
	if let Err(reason) = check(staged).await? {
		tracing::error!(reason, "the database waiting to be restored is damaged, so it was discarded");
		copies.unstage()?;
		return Ok(false);
	}
	if file.exists() {
		copies.add(CopyKind::BeforeRestore, &tokio::fs::read(file).await?).await?;
	}
	tokio::fs::rename(staged, file).await?;
	tracing::info!("the database was replaced by the copy chosen for restore");
	Ok(true)
}

async fn recover(file: &Path, copies: &Copies, reason: &str) -> Result<Recovery> {
	for copy in copies.list()? {
		let source = copies.path(&copy.name)?;
		if check(&source).await?.is_err() {
			continue;
		}
		let damaged = file.with_extension(format!("db.damaged-{}", Utc::now().format("%Y%m%d-%H%M%S")));
		tokio::fs::copy(file, &damaged).await?;
		restrict(&damaged, 0o600)?;
		write_private(file, &tokio::fs::read(&source).await?).await?;
		tracing::error!(reason, copy = copy.name, damaged = %damaged.display(), "the database was damaged and was replaced by its newest copy");
		return Ok(Recovery { copy: copy.name, damaged });
	}
	Err(CommonError::Conflict(format!(
		"the database {} is damaged ({reason}) and {} has no usable copy. Run `obsidian database restore <file>` with a copy of your own, \
		 or move the file away to start with an empty panel",
		file.display(),
		copies.dir().display()
	)))
}
