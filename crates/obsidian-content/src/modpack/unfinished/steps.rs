use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, TaskHandle, Unfinished};
use obsidian_instances::InstanceManager;

use super::{InstallSource, InstallStep, Tracked};
use crate::archive;
use crate::http::{self, Checksums};
use crate::manager::ContentManager;
use crate::modpack::{join_relative, parse_pack};
use crate::platform::Platform;
use crate::serverimport::{archive_path, load_prepared};

impl ContentManager {
	/// Runs the steps an install has left, saving after each one. `archive` is the pack the install
	/// started from; a resumed install downloads it again when a step needs it.
	pub(crate) async fn advance(
		&self,
		instances: &InstanceManager,
		tracked: &mut Tracked,
		directory: &Path,
		archive: Option<&Path>,
		task: &TaskHandle,
	) -> Result<usize> {
		let mut installed = 0;
		loop {
			let next = match tracked.progress.step {
				InstallStep::Files => {
					installed += self.fetch_pending(tracked, directory, None, task, (0.1, 0.9)).await?;
					InstallStep::Overrides
				}
				InstallStep::Overrides => {
					self.apply_overrides(tracked, directory, archive, task).await?;
					InstallStep::Done
				}
				InstallStep::Extract => {
					installed += self.extract_server(instances, tracked, directory, archive, task).await?;
					InstallStep::Install
				}
				InstallStep::Install => {
					task.progress(0.6, "Installing server");
					instances.install_and_wait(tracked.instance_id).await?;
					if tracked.progress.script_digest.is_some() {
						self.refresh(tracked.instance_id).await?;
					}
					InstallStep::Done
				}
				InstallStep::Build => {
					return Err(CommonError::Conflict("a server pack build cannot be resumed".into()));
				}
				InstallStep::Done => return Ok(installed),
			};
			tracked.progress.step = next;
			self.save_tracked(tracked).await?;
		}
	}

	pub(crate) async fn download_pack(&self, platform: Platform, project_id: &str, version_id: &str) -> Result<Unfinished> {
		let version = self.provider(platform)?.version(project_id, version_id).await?;
		let url = version
			.download_url
			.as_deref()
			.ok_or_else(|| CommonError::Conflict("this modpack must be downloaded manually".into()))?;
		let staged = self.staged_download();
		let checksums = Checksums { sha1: version.sha1.as_deref(), sha256: version.sha256.as_deref() };
		http::download_to(&self.http, url, staged.path(), checksums).await?;
		Ok(staged)
	}

	/// Overrides win over downloaded files, so a missing file the overrides supply is no longer missing.
	async fn apply_overrides(&self, tracked: &mut Tracked, directory: &Path, archive: Option<&Path>, task: &TaskHandle) -> Result<()> {
		task.progress(0.9, "Applying overrides");
		let downloaded;
		let source = match archive {
			Some(path) => path.to_owned(),
			None if tracked.progress.source == InstallSource::ServerPack => self.server_archive(tracked, task).await?,
			None => {
				downloaded = self.download_pack(tracked.platform, &tracked.project_id, &tracked.version_id).await?;
				downloaded.path().to_owned()
			}
		};
		let overrides = parse_pack(tracked.platform, source.clone()).await?.overrides;
		let target = directory.to_owned();
		archive::on_task(task, 0.9, 0.99, move |progress| {
			archive::extract_prefixes(archive::file_reader(&source)?, &overrides, &target, Some(progress))
		})
		.await?;
		tracked.progress.files.retain(|file| !supplied(directory, file.target.as_deref()));
		Ok(())
	}

	async fn extract_server(
		&self,
		instances: &InstanceManager,
		tracked: &mut Tracked,
		directory: &Path,
		archive: Option<&Path>,
		task: &TaskHandle,
	) -> Result<usize> {
		let source = match archive {
			Some(path) => path.to_owned(),
			None => self.server_archive(tracked, task).await?,
		};
		let Some(digest) = tracked.progress.script_digest.clone() else {
			task.progress(0.2, "Extracting server pack");
			return self.register_standard_pack(tracked.instance_id, directory, source, task).await;
		};
		instances.acknowledge_scripts(tracked.instance_id, &digest, tracked.owner).await?;
		task.progress(0.2, "Extracting server files");
		let target = directory.to_owned();
		archive::on_task(task, 0.2, 0.3, move |progress| {
			archive::extract_all(archive::file_reader(&source)?, &target, Some(progress))
		})
		.await?;
		Ok(0)
	}

	/// The server pack checked when the install started, or the same pack downloaded and checked again.
	/// An install script that changed since it was acknowledged is refused.
	async fn server_archive(&self, tracked: &mut Tracked, task: &TaskHandle) -> Result<PathBuf> {
		let cache = &self.paths.cache_dir;
		if let Some(id) = tracked.progress.prepared_id.as_deref()
			&& let Ok((_, path)) = load_prepared(cache, id, tracked.owner).await
			&& tokio::fs::try_exists(&path).await.unwrap_or(false)
		{
			return Ok(path);
		}
		let provider = self.provider(tracked.platform)?;
		let (id, server) = self
			.prepare_server_pack(tracked.owner, tracked.platform, provider.as_ref(), &tracked.project_id, &tracked.version_id, task)
			.await?;
		let digest = server.report.as_ref().filter(|_| server.bootstrap).map(|report| report.digest.as_str());
		if digest != tracked.progress.script_digest.as_deref() {
			return Err(CommonError::Conflict(
				"the server pack changed since this install started, so remove this server and create it again".into(),
			));
		}
		tracked.progress.prepared_id = Some(id.clone());
		archive_path(cache, &id)
	}
}

fn supplied(directory: &Path, target: Option<&str>) -> bool {
	target
		.and_then(|target| join_relative(directory, target).ok())
		.is_some_and(|path| path.is_file())
}
