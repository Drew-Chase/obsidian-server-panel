#[cfg(test)]
mod tests;

mod branding;
mod manifest;
mod mrpack;
mod listing;
mod official;
pub(crate) use listing::{ListedFile, Listing, Origin, PackEnv, read};
pub(crate) use mrpack::ensure_trusted;

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use futures_util::{StreamExt, stream};
use obsidian_common::{CommonError, Loader, Result, TaskHandle, UserId, ensure_room};
use obsidian_instances::{CreateInstance, InstanceManager};
use serde_json::{Value, json};

use crate::archive;
use crate::http::{self, Checksums};
use crate::icon;
use crate::manager::store;
use crate::manager::{ContentManager, NewRecord, safe_filename};
use crate::model::{ModpackRequest, PackSource};
use crate::platform::{Kind, Platform};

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
		task.progress(0.02, "Resolving modpack");
		let provider = self.provider(request.platform)?;
		let version = provider.version(&request.project_id, &request.version_id).await?;
		let url = version
			.download_url
			.as_deref()
			.ok_or_else(|| CommonError::Conflict("this modpack must be downloaded manually".into()))?;
		task.progress(0.05, "Downloading modpack");
		let staged = self.staged_download();
		let checksums = Checksums { sha1: version.sha1.as_deref(), sha256: version.sha256.as_deref() };
		http::download_to(&self.http, url, staged.path(), checksums).await?;
		let pack = parse_pack(request.platform, staged.path().to_owned()).await?;
		let Pack {
			name,
			mc_version,
			loader,
			loader_version,
			files,
			overrides,
		} = pack;
		let estimate = tokio::fs::metadata(staged.path()).await.map_or(0, |meta| meta.len()).saturating_add(files.len() as u64 * AVERAGE_MOD_BYTES);
		ensure_room(&self.paths.instances_dir, estimate, "this modpack")?;
		task.progress(0.1, "Creating instance");
		let instance = self
			.create_instance(
				instances,
				CreateInstance {
					name: request.name.unwrap_or(name),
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
			)
			.await?;
		let (instance_id, directory) = (instance.id, instance.directory);
		let warnings = self
			.apply_branding(instances, instance_id, provider.as_ref(), &request.project_id)
			.await;
		let total = files.len().max(1);
		let mut completed = 0usize;
		let mut installed = 0usize;
		let mut failed = Vec::new();
		let mut outcomes = stream::iter(files)
			.map(|file| self.fetch_pack_file(instance_id, &directory, file))
			.buffer_unordered(FILE_CONCURRENCY);
		while let Some((label, outcome)) = outcomes.next().await {
			completed += 1;
			task.progress(
				0.1 + 0.8 * completed as f32 / total as f32,
				format!("Installed {completed} of {total}"),
			);
			match outcome {
				Ok(()) => installed += 1,
				Err(error) => failed.push(json!({ "file": label, "error": error.to_string() })),
			}
		}
		task.progress(0.9, "Applying overrides");
		let (source, target) = (staged.path().to_owned(), directory.clone());
		archive::on_task(task, 0.9, 0.99, move |progress| {
			archive::extract_prefixes(archive::file_reader(&source)?, &overrides, &target, Some(progress))
		})
		.await?;
		Ok(json!({ "instance_id": instance_id, "installed": installed, "failed": failed, "warnings": warnings }))
	}

	async fn fetch_pack_file(&self, instance_id: i64, directory: &Path, file: PackFile) -> (String, Result<()>) {
		let label = file.path.clone().unwrap_or_else(|| match &file.source {
			Source::Direct { url, .. } => url.clone(),
			Source::CurseForge { project_id, file_id } => format!("curseforge {project_id}/{file_id}"),
		});
		let outcome = self.write_pack_file(instance_id, directory, file).await;
		(label, outcome)
	}

	async fn write_pack_file(&self, instance_id: i64, directory: &Path, file: PackFile) -> Result<()> {
		let (relative, url, sha1, sha256, link) = match file.source {
			Source::Direct { url, sha1 } => {
				mrpack::ensure_trusted(&url)?;
				let relative = file
					.path
					.ok_or_else(|| CommonError::Invalid("modpack file has no destination".into()))?;
				(relative, url, sha1, None, None)
			}
			Source::CurseForge { project_id, file_id } => {
				let version = self
					.provider(Platform::CurseForge)?
					.version(&project_id, &file_id)
					.await?;
				let url = version.download_url.clone().ok_or_else(|| {
					CommonError::Conflict(format!("CurseForge file {file_id} must be downloaded manually"))
				})?;
				let relative = format!("mods/{}", safe_filename(&version.file_name)?);
				(relative, url, version.sha1, version.sha256, Some((project_id, version.id)))
			}
		};
		let target = join_relative(directory, &relative)?;
		let checksums = Checksums { sha1: sha1.as_deref(), sha256: sha256.as_deref() };
		http::download_to(&self.http, &url, &target, checksums).await?;
		self.register_pack_mod(instance_id, &relative, link, &target).await
	}

	async fn register_pack_mod(
		&self,
		instance_id: i64,
		relative: &str,
		link: Option<(String, String)>,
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
			project_id: link.as_ref().map(|(project, _)| project.as_str()),
			version_id: link.as_ref().map(|(_, version)| version.as_str()),
			platform: link.as_ref().map(|_| Platform::CurseForge),
			kind,
			icon: jar_icon(jar.to_owned()).await,
		};
		store::insert(self.db.pool(), &record).await?;
		Ok(())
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
