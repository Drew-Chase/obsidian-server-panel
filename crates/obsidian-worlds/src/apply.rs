//! Carries out a checked change on the server folder. Folders are moved aside before they are deleted and new worlds are
//! unpacked beside the server first, so a failure never leaves half a world under a real name.

use std::path::{Path, PathBuf};

use obsidian_common::{Result, TaskHandle, Unfinished};
use obsidian_instances::{read_server_properties, write_server_properties};

use crate::archive::{self, STAGED};
use crate::manager::{WorldChange, blocking};
use crate::model::WorldOutcome;
use crate::name::{LEVEL_NAME_KEY, LEVEL_SEED_KEY, WORK_PREFIX, folder_names, normalize_seed};
use crate::scan;

pub(crate) async fn apply(dir: &Path, active: &str, change: &WorldChange, task: &TaskHandle) -> Result<WorldOutcome> {
	let mut outcome = WorldOutcome {
		active: active.to_owned(),
		active_changed: false,
		replaced: None,
		snapshot: None,
	};
	match change {
		WorldChange::Import { archive, name, replace, activate } => {
			task.progress(0.0, "Unpacking the world");
			let staging = unpack(dir, archive, task).await?;
			let old = if *replace && scan::has_level(dir, name) {
				task.progress(0.95, format!("Replacing {name}"));
				match Aside::take(dir, name).await {
					Ok(old) => Some(old),
					Err(error) => {
						discard(staging).await;
						return Err(error);
					}
				}
			} else {
				None
			};
			if let Err(error) = place(dir, staging, name).await {
				if let Some(old) = old {
					old.restore().await;
				}
				return Err(error);
			}
			if let Some(old) = old {
				old.discard().await;
				outcome.replaced = Some(name.clone());
			}
			outcome.active_changed = name == active;
			if *activate && name != active {
				set_properties(dir, &[(LEVEL_NAME_KEY, name)]).await?;
				outcome.active = name.clone();
				outcome.active_changed = true;
			}
		}
		WorldChange::Reset { seed } => {
			task.progress(0.9, format!("Deleting {active}"));
			Aside::take(dir, active).await?.discard().await;
			set_properties(dir, &[(LEVEL_SEED_KEY, &normalize_seed(seed)?)]).await?;
			outcome.replaced = Some(active.to_owned());
			outcome.active_changed = true;
		}
		WorldChange::Create { name, seed } => {
			set_properties(dir, &[(LEVEL_NAME_KEY, name), (LEVEL_SEED_KEY, &normalize_seed(seed)?)]).await?;
			outcome.active = name.clone();
			outcome.active_changed = true;
		}
		WorldChange::Activate { name } => {
			set_properties(dir, &[(LEVEL_NAME_KEY, name)]).await?;
			outcome.active = name.clone();
			outcome.active_changed = true;
		}
		WorldChange::Delete { name } => {
			task.progress(0.9, format!("Deleting {name}"));
			Aside::take(dir, name).await?.discard().await;
			outcome.replaced = Some(name.clone());
		}
	}
	Ok(outcome)
}

async fn unpack(dir: &Path, archive: &Path, task: &TaskHandle) -> Result<Unfinished> {
	let staging = Unfinished::new(dir.join(format!("{WORK_PREFIX}import")));
	clear(staging.path()).await?;
	let (source, target, progress) = (archive.to_path_buf(), staging.path().to_path_buf(), task.clone());
	let unpacked = blocking(move || {
		archive::unpack(&source, &target, |fraction| progress.progress(fraction * 0.9, "Unpacking the world")).map(drop)
	})
	.await;
	match unpacked {
		Ok(()) => Ok(staging),
		Err(error) => {
			discard(staging).await;
			Err(error)
		}
	}
}

/// Moves the staged folders into place. When one cannot be moved, the ones already placed go back to the staging folder.
async fn place(dir: &Path, staging: Unfinished, name: &str) -> Result<()> {
	let mut placed = Vec::new();
	let mut outcome = Ok(());
	for (staged, folder) in STAGED.iter().zip(folder_names(name)) {
		let source = staging.path().join(staged);
		if !source.exists() {
			continue;
		}
		if let Err(error) = tokio::fs::rename(&source, dir.join(&folder)).await {
			outcome = Err(error.into());
			break;
		}
		placed.push((source, folder));
	}
	if outcome.is_err() {
		for (source, folder) in placed {
			if let Err(error) = tokio::fs::rename(dir.join(&folder), &source).await {
				tracing::warn!(%error, folder, "could not take back a placed world folder");
			}
		}
	}
	discard(staging).await;
	outcome
}

/// Every folder of a world, moved into the trash folder and not yet deleted.
struct Aside {
	dir: PathBuf,
	trash: Unfinished,
	moved: Vec<String>,
}

impl Aside {
	/// When a folder cannot be moved, the ones already moved go back.
	async fn take(dir: &Path, name: &str) -> Result<Self> {
		let trash = dir.join(format!("{WORK_PREFIX}trash"));
		clear(&trash).await?;
		tokio::fs::create_dir(&trash).await?;
		let mut aside = Self { dir: dir.to_path_buf(), trash: Unfinished::new(trash), moved: Vec::new() };
		for folder in scan::existing_folders(dir, name) {
			if let Err(error) = tokio::fs::rename(dir.join(&folder), aside.trash.path().join(&folder)).await {
				aside.restore().await;
				return Err(error.into());
			}
			aside.moved.push(folder);
		}
		Ok(aside)
	}

	async fn restore(self) {
		for folder in &self.moved {
			if let Err(error) = tokio::fs::rename(self.trash.path().join(folder), self.dir.join(folder)).await {
				tracing::warn!(%error, folder, "could not put a world folder back; it is in the trash folder");
				self.trash.keep();
				return;
			}
		}
		discard(self.trash).await;
	}

	async fn discard(self) {
		discard(self.trash).await;
	}
}

/// Deletes unfinished work off the async threads, because a world can hold many thousands of files.
async fn discard(work: Unfinished) {
	let _ = blocking(move || {
		drop(work);
		Ok(())
	})
	.await;
}

async fn clear(path: &Path) -> Result<()> {
	let owned = path.to_path_buf();
	blocking(move || match std::fs::remove_dir_all(&owned) {
		Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
		_ => Ok(()),
	})
	.await
}

async fn set_properties(dir: &Path, values: &[(&str, &str)]) -> Result<()> {
	let mut properties = read_server_properties(dir).await?;
	for (key, value) in values {
		properties.insert((*key).to_owned(), (*value).to_owned());
	}
	write_server_properties(dir, &properties).await
}
