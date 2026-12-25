#[cfg(test)]
mod tests;

mod branding;
pub(crate) mod launcher;
mod manifest;
mod mrpack;
mod listing;
mod official;
mod unfinished;
pub(crate) use listing::{ListedFile, Listing, Origin, PackEnv, read};
pub(crate) use mrpack::ensure_trusted;
pub use unfinished::{FileOrigin, InstallSource, InstallStep, PendingFile, UnfinishedInstall};
pub(crate) use unfinished::Progress;

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use obsidian_common::{CommonError, Loader, Result, TaskHandle, UserId, ensure_room};
use obsidian_instances::{CreateInstance, InstanceManager};
use serde_json::{Value, json};

use crate::archive;
use crate::icon;
use crate::manager::store;
use crate::manager::{ContentManager, NewRecord, safe_filename};
use crate::model::{ModpackRequest, PackSource};
use crate::platform::{ContentPlatform, Kind, Platform};
pub(crate) use unfinished::failures;

pub(crate) const MANUAL_DOWNLOAD: &str = "the author of this modpack does not allow other apps to download it; if its page offers server files, download them there and use Import server zip";
const FILE_CONCURRENCY: usize = 6;
const AVERAGE_MOD_BYTES: u64 = 4 * 1024 * 1024;

pub(super) struct Pack {
	name: String,
	mc_version: String,
	loader: Loader,
	loader_version: Option<String>,
	files: Vec<PackFile>,
	overrides: Vec<String>,
}

pub(super) struct PackFile {
	path: Option<String>,
	source: Source,
}

pub(super) enum Source {
	Direct { url: String, sha1: Option<String> },
	CurseForge { project_id: String, file_id: String },
}

impl ContentManager {
	pub fn start_modpack(
		&self,
		instances: Arc<InstanceManager>,
		owner: UserId,
		request: ModpackRequest,
	) -> Result<u64> {
		if !request.accept_eula {
			return Err(CommonError::Invalid(
				"the Minecraft EULA must be accepted to create a server".into(),
			));
		}
		let task = self.tasks.create(
			"modpack.install",
			format!("Installing modpack {}", request.project_id),
			Some(owner),
		);
		let id = task.id();
		let manager = self.clone();
		tokio::spawn(async move {
			manager.run_creation(&instances, &task, manager.run_modpack(&instances, owner, request, &task)).await;
		});
		Ok(id)
	}

	async fn run_modpack(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		request: ModpackRequest,
		task: &TaskHandle,
	) -> Result<Value> {
		if request.source == PackSource::ServerPack {
			return self.install_server_pack(instances, owner, request, task).await;
		}
		task.progress(0.02, "Downloading modpack");
		let staged = self.download_pack(request.platform, &request.project_id, &request.version_id).await?;
		let progress = Progress::new(InstallSource::Client, InstallStep::Files);
		self.install_listed(instances, owner, request, staged.path(), progress, task).await
	}

	/// Installs a pack that lists its files instead of carrying them.
	async fn install_listed(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		request: ModpackRequest,
		archive_file: &Path,
		mut progress: Progress,
		task: &TaskHandle,
	) -> Result<Value> {
		let provider = self.provider(request.platform)?;
		let Pack { name, mc_version, loader, loader_version, files, .. } = parse_pack(request.platform, archive_file.to_owned()).await?;
		let estimate = tokio::fs::metadata(archive_file).await.map_or(0, |meta| meta.len()).saturating_add(files.len() as u64 * AVERAGE_MOD_BYTES);
		ensure_room(&self.paths.instances_dir, estimate, "this modpack")?;
		task.progress(0.1, "Creating instance");
		progress.files = files.into_iter().enumerate().map(|(index, file)| file.pending(index)).collect();
		let (instance, mut tracked) = self
			.create_tracked(
				instances,
				CreateInstance {
					name: request.name.unwrap_or(name),
					slug: None,
					accept_eula: request.accept_eula,
					loader,
					mc_version,
					loader_version,
					java_runtime_id: None,
					java_component: None,
					port: None,
					upnp_enabled: None,
					imported: false,
					defer_install: false,
				},
				owner,
				task,
				(request.platform, &request.project_id, &request.version_id),
				progress,
			)
			.await?;
		let warnings = self
			.apply_branding(instances, instance.id, provider.as_ref(), &request.project_id)
			.await;
		let installed = self.advance(instances, &mut tracked, &instance.directory, Some(archive_file), task).await?;
		self.settle(&tracked).await?;
		Ok(json!({
			"instance_id": instance.id,
			"installed": installed,
			"failed": failures(&tracked.progress),
			"unfinished": !tracked.progress.files.is_empty(),
			"warnings": warnings,
		}))
	}

	/// CurseForge packs name a project and a file, not a path. Old Forge loads mods from zips too, so only the project tells.
	pub(crate) async fn pack_file_path(&self, provider: &dyn ContentPlatform, project_id: &str, file_name: &str) -> Result<String> {
		let name = safe_filename(file_name)?;
		let folder = if name.to_ascii_lowercase().ends_with(".jar") { "mods" } else { provider.pack_folder(project_id).await? };
		Ok(format!("{folder}/{name}"))
	}

	pub(super) async fn register_pack_mod(
		&self,
		instance_id: i64,
		relative: &str,
		link: Option<(Platform, String, String)>,
		jar: &Path,
	) -> Result<()> {
		let Some((folder, name)) = relative.split_once('/') else {
			return Ok(());
		};
		if name.contains('/') || !matches!(folder, "mods" | "plugins") {
			return Ok(());
		}
		let kind = if folder == "plugins" { Kind::Plugin } else { Kind::Mod };
		let record = NewRecord {
			instance_id,
			filename: name,
			project_id: link.as_ref().map(|(_, project, _)| project.as_str()),
			version_id: link.as_ref().map(|(_, _, version)| version.as_str()),
			platform: link.as_ref().map(|(platform, _, _)| *platform),
			kind,
			icon: jar_icon(jar.to_owned()).await,
		};
		match store::insert(self.db.pool(), &record).await {
			Err(CommonError::Conflict(_)) => Ok(()),
			outcome => outcome.map(drop),
		}
	}
}

impl PackFile {
	fn pending(self, index: usize) -> PendingFile {
		match self.source {
			Source::Direct { url, sha1 } => {
				let mut file = PendingFile::new(
					index,
					self.path.clone().unwrap_or_else(|| url.clone()),
					FileOrigin::Direct { url, sha1: sha1.clone() },
					self.path,
				);
				file.sha1 = sha1;
				file
			}
			Source::CurseForge { project_id, file_id } => PendingFile::new(
				index,
				format!("CurseForge file {file_id}"),
				FileOrigin::Platform { platform: Platform::CurseForge, project_id, version_id: file_id },
				None,
			),
		}
	}
}

async fn parse_pack(platform: Platform, archive_file: PathBuf) -> Result<Pack> {
	archive::blocking(move || {
		let source = archive::file_reader(&archive_file)?;
		match platform {
			Platform::Modrinth => mrpack::parse(source),
			Platform::CurseForge => manifest::parse(source),
			_ => Err(CommonError::Invalid("only Modrinth and CurseForge host modpacks".into())),
		}
	})
	.await
}

async fn jar_icon(jar: PathBuf) -> Option<Vec<u8>> {
	archive::blocking(move || Ok(icon::extract_file(&jar))).await.ok().flatten()
}

fn join_relative(root: &Path, relative: &str) -> Result<PathBuf> {
	let path = Path::new(relative);
	if relative.is_empty()
		|| !path
			.components()
			.all(|component| matches!(component, Component::Normal(_)))
	{
		return Err(CommonError::Invalid(format!("unsafe path in modpack: {relative}")));
	}
	Ok(root.join(path))
}

fn loader_build(loader: Loader, mc_version: &str, version: &str) -> String {
	match loader {
		Loader::Forge if !version.starts_with(&format!("{mc_version}-")) => format!("{mc_version}-{version}"),
		_ => version.to_owned(),
	}
}

pub(crate) fn loader_named(name: &str) -> Option<Loader> {
	match name {
		"forge" => Some(Loader::Forge),
		"neoforge" => Some(Loader::NeoForge),
		"fabric" => Some(Loader::Fabric),
		"quilt" => Some(Loader::Quilt),
		_ => None,
	}
}
