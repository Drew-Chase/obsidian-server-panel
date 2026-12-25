use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures_util::{StreamExt, stream};
use obsidian_common::{CommonError, Result, TaskHandle, Unfinished, ensure_room};

use super::{FileOrigin, PendingFile, Tracked, UnfinishedInstall, store};
use crate::archive;
use crate::http::{self, Checksums};
use crate::manager::{ContentManager, jar_filename, verify_checksums};
use crate::modpack::{FILE_CONCURRENCY, join_relative, mrpack};
use crate::platform::Platform;

const SAVE_INTERVAL: Duration = Duration::from_secs(1);

impl ContentManager {
	/// Downloads the pending files, or only those named in `keys`, and keeps the ones that still fail.
	/// Progress is saved as it goes, so a restart halfway only repeats the files still in flight.
	pub(crate) async fn fetch_pending(
		&self,
		tracked: &mut Tracked,
		directory: &Path,
		keys: Option<&HashSet<String>>,
		task: &TaskHandle,
		(start, end): (f32, f32),
	) -> Result<usize> {
		let (chosen, mut kept): (Vec<_>, Vec<_>) = std::mem::take(&mut tracked.progress.files)
			.into_iter()
			.partition(|file| keys.is_none_or(|keys| keys.contains(&file.key)));
		let mut remaining: HashMap<String, PendingFile> = chosen.iter().map(|file| (file.key.clone(), file.clone())).collect();
		let total = chosen.len().max(1);
		let instance_id = tracked.instance_id;
		let mut outcomes = stream::iter(chosen)
			.map(|file| self.fetch_one(instance_id, directory, file))
			.buffer_unordered(FILE_CONCURRENCY);
		let (mut completed, mut installed) = (0usize, 0usize);
		let mut saved = Instant::now();
		while let Some((file, outcome)) = outcomes.next().await {
			completed += 1;
			task.progress(start + (end - start) * completed as f32 / total as f32, format!("Installed {completed} of {total}"));
			remaining.remove(&file.key);
			match outcome {
				Ok(()) => installed += 1,
				Err(_) => kept.push(file),
			}
			if saved.elapsed() >= SAVE_INTERVAL {
				let mut snapshot = tracked.progress.clone();
				snapshot.files = kept.iter().chain(remaining.values()).cloned().collect();
				store::save(self.db.pool(), instance_id, &snapshot).await?;
				saved = Instant::now();
			}
		}
		drop(outcomes);
		sort_files(&mut kept);
		tracked.progress.files = kept;
		self.save_tracked(tracked).await?;
		Ok(installed)
	}

	async fn fetch_one(&self, instance_id: i64, directory: &Path, mut file: PendingFile) -> (PendingFile, Result<()>) {
		let outcome = self.try_fetch(instance_id, directory, &mut file).await;
		file.error = outcome.as_ref().err().map(reason);
		(file, outcome)
	}

	async fn try_fetch(&self, instance_id: i64, directory: &Path, file: &mut PendingFile) -> Result<()> {
		match file.origin.clone() {
			FileOrigin::Direct { url, sha1 } => {
				mrpack::ensure_trusted(&url)?;
				let relative = file
					.target
					.clone()
					.ok_or_else(|| CommonError::Invalid("modpack file has no destination".into()))?;
				file.sha1 = sha1;
				let path = self.download_pending(directory, &relative, &url, file).await?;
				self.register_pack_mod(instance_id, &relative, None, &path).await
			}
			FileOrigin::Platform { platform, project_id, version_id } => {
				let provider = self.provider(platform)?;
				let version = provider.version(&project_id, &version_id).await?;
				let relative = match file.target.clone() {
					Some(target) => target,
					None => self.pack_file_path(provider.as_ref(), &project_id, &version.file_name).await?,
				};
				file.target = Some(relative.clone());
				file.label = version.file_name.clone();
				file.sha1 = version.sha1.clone();
				file.sha256 = version.sha256.clone();
				let Some(url) = version.download_url.as_deref() else {
					file.blocked = true;
					file.page_url = self.file_page(platform, &project_id, &version_id).await;
					return Err(CommonError::Conflict(format!(
						"the author of {} does not allow automatic downloads, so download it by hand and upload it",
						version.file_name
					)));
				};
				file.blocked = false;
				let path = self.download_pending(directory, &relative, url, file).await?;
				self.register_pack_mod(instance_id, &relative, Some((platform, project_id, version.id)), &path).await
			}
			FileOrigin::Manual => Err(CommonError::Conflict("this file cannot be downloaded automatically, so upload it by hand".into())),
		}
	}

	async fn download_pending(&self, directory: &Path, relative: &str, url: &str, file: &PendingFile) -> Result<PathBuf> {
		let target = join_relative(directory, relative)?;
		if !already_present(&target, file).await {
			let checksums = Checksums { sha1: file.sha1.as_deref(), sha256: file.sha256.as_deref() };
			http::download_to(&self.http, url, &target, checksums).await?;
		}
		Ok(target)
	}

	async fn file_page(&self, platform: Platform, project_id: &str, version_id: &str) -> Option<String> {
		let website = self.detail(platform, project_id).await.ok()?.links.website?;
		let website = website.strip_prefix("https://").map(|_| website.trim_end_matches('/'))?;
		Some(match platform {
			Platform::CurseForge => format!("{website}/files/{version_id}"),
			Platform::Modrinth => format!("{website}/version/{version_id}"),
			Platform::Hangar | Platform::Spiget => website.to_owned(),
		})
	}

	/// Puts a file the user downloaded by hand in place of a missing one. A file with a published
	/// checksum must match it.
	pub async fn supply_install_file(&self, instance_id: i64, key: &str, file_name: &str, bytes: Vec<u8>) -> Result<Option<UnfinishedInstall>> {
		let pool = self.db.pool();
		store::claim(pool, instance_id, false).await?;
		let tracked = match self.place_supplied(instance_id, key, file_name, bytes).await {
			Ok(tracked) => tracked,
			Err(error) => {
				store::release(pool, instance_id).await?;
				return Err(error);
			}
		};
		self.settle(&tracked).await?;
		if tracked.progress.finished() {
			return Ok(None);
		}
		self.unfinished_install(instance_id).await.map(Some)
	}

	async fn place_supplied(&self, instance_id: i64, key: &str, file_name: &str, bytes: Vec<u8>) -> Result<Tracked> {
		let mut tracked = store::get(self.db.pool(), instance_id)
			.await?
			.ok_or_else(|| CommonError::NotFound("unfinished modpack install".into()))?
			.tracked()?;
		let index = tracked
			.progress
			.files
			.iter()
			.position(|file| file.key == key)
			.ok_or_else(|| CommonError::NotFound("missing modpack file".into()))?;
		let file = &tracked.progress.files[index];
		let (sha1, sha256) = (file.sha1.clone(), file.sha256.clone());
		let (bytes, matches) = archive::blocking(move || {
			let matches = verify_checksums(&bytes, sha1.as_deref(), sha256.as_deref()).is_ok();
			Ok((bytes, matches))
		})
		.await?;
		if !matches {
			return Err(CommonError::Invalid(format!(
				"this is not the file the modpack lists as {}, because its checksum differs",
				file.label
			)));
		}
		let relative = match &file.target {
			Some(target) => target.clone(),
			None => format!("mods/{}", jar_filename(file_name)?),
		};
		let link = match &file.origin {
			FileOrigin::Platform { platform, project_id, version_id } => Some((*platform, project_id.clone(), version_id.clone())),
			FileOrigin::Direct { .. } | FileOrigin::Manual => None,
		};
		let target = join_relative(&self.paths.instance_dir(instance_id), &relative)?;
		write_atomically(&target, &bytes).await?;
		self.register_pack_mod(instance_id, &relative, link, &target).await?;
		tracked.progress.files.remove(index);
		Ok(tracked)
	}
}

async fn already_present(target: &Path, file: &PendingFile) -> bool {
	if file.sha1.is_none() && file.sha256.is_none() {
		return false;
	}
	let (target, sha1, sha256) = (target.to_owned(), file.sha1.clone(), file.sha256.clone());
	archive::blocking(move || {
		let bytes = std::fs::read(&target)?;
		verify_checksums(&bytes, sha1.as_deref(), sha256.as_deref())
	})
	.await
	.is_ok()
}

async fn write_atomically(target: &Path, bytes: &[u8]) -> Result<()> {
	let parent = target
		.parent()
		.ok_or_else(|| CommonError::Invalid(format!("no folder for {}", target.display())))?;
	ensure_room(parent, bytes.len() as u64, "this file")?;
	tokio::fs::create_dir_all(parent).await?;
	let mut name = std::ffi::OsString::from(".");
	name.push(target.file_name().unwrap_or_default());
	name.push(".upload");
	let partial = Unfinished::new(target.with_file_name(name));
	tokio::fs::write(partial.path(), bytes).await?;
	partial.commit(target).await?;
	Ok(())
}

pub(super) fn sort_files(files: &mut [PendingFile]) {
	files.sort_by_key(|file| file.key.parse::<usize>().unwrap_or(usize::MAX));
}

pub(super) fn reason(error: &CommonError) -> String {
	match error {
		CommonError::Conflict(message) | CommonError::Invalid(message) | CommonError::NotFound(message) => message.clone(),
		error => error.to_string(),
	}
}
