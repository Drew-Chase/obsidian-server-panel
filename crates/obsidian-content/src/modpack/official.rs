use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Loader, Result, TaskHandle, Unfinished, UserId};
use obsidian_instances::{CreateInstance, InstanceManager};
use serde_json::{Value, json};

use super::{InstallSource, InstallStep, Progress, launcher, loader_named, mrpack, parse_pack};
use crate::archive;
use crate::http::{self, Checksums};
use crate::manager::ContentManager;
use crate::model::{ModpackRequest, ProjectVersion, ServerPackRequest};
use crate::platform::{ContentPlatform, Platform};
use crate::serverimport::{
	PreparedServer, archive_path, is_bootstrapper, load_prepared, new_id, now, save_prepared, zip_report,
};

impl ContentManager {
	pub fn start_server_pack_prepare(&self, owner: UserId, request: ServerPackRequest) -> Result<u64> {
		let task = self.tasks.create(
			"serverpack.prepare",
			format!("Checking server pack {}", request.project_id),
			Some(owner),
		);
		let id = task.id();
		let manager = self.clone();
		tokio::spawn(async move {
			let work = async {
				let provider = manager.provider(request.platform)?;
				manager
					.prepare_server_pack(
						owner,
						request.platform,
						provider.as_ref(),
						&request.project_id,
						&request.version_id,
						&task,
					)
					.await
			};
			match task.cancellable(work).await {
				Ok((prepared_id, server)) => task.finish(json!({
					"prepared_id": prepared_id,
					"bootstrap": server.bootstrap,
					"report": server.report,
				})),
				Err(error) => task.fail(error),
			}
		});
		Ok(id)
	}

	pub(crate) async fn install_server_pack(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		request: ModpackRequest,
		task: &TaskHandle,
	) -> Result<Value> {
		let provider = self.provider(request.platform)?;
		let (prepared_id, server, archive_file) = match request.prepared_id.clone() {
			Some(id) => {
				let (server, archive_file) = load_prepared(&self.paths.cache_dir, &id, owner).await?;
				(id, server, archive_file)
			}
			None => {
				let (id, server) = self
					.prepare_server_pack(
						owner,
						request.platform,
						provider.as_ref(),
						&request.project_id,
						&request.version_id,
						task,
					)
					.await?;
				let archive_file = archive_path(&self.paths.cache_dir, &id)?;
				(id, server, archive_file)
			}
		};
		if server.platform != request.platform as u8
			|| server.project_id != request.project_id
			|| server.version_id != request.version_id
		{
			return Err(CommonError::Conflict("the prepared server does not match this request".into()));
		}
		let mut progress = Progress::new(InstallSource::ServerPack, InstallStep::Extract);
		progress.prepared_id = Some(prepared_id);
		if server.bootstrap {
			let digest = server.report.as_ref().map(|report| report.digest.as_str());
			if digest.is_none() || request.script_ack.as_deref() != digest {
				return Err(CommonError::Conflict(
					"acknowledge this server's install script before creating the server".into(),
				));
			}
			progress.script_digest = digest.map(str::to_owned);
			return self.install_bootstrap(instances, owner, &request, &server, archive_file, progress, task).await;
		}
		let checked = archive_file.clone();
		if archive::blocking(move || Ok(mrpack::is_mrpack(&archive::open_file(&checked)?))).await? {
			progress.step = InstallStep::Files;
			return self.install_listed(instances, owner, request, &archive_file, progress, task).await;
		}
		self.install_standard(instances, owner, &request, archive_file, progress, task).await
	}

	pub(crate) async fn prepare_server_pack(
		&self,
		owner: UserId,
		platform: Platform,
		provider: &dyn ContentPlatform,
		project_id: &str,
		version_id: &str,
		task: &TaskHandle,
	) -> Result<(String, PreparedServer)> {
		task.progress(0.05, "Finding the official server pack");
		let pack = provider
			.server_pack(project_id, version_id)
			.await?
			.ok_or_else(|| CommonError::Conflict("this version has no official server pack".into()))?;
		let url = pack
			.download_url
			.as_deref()
			.ok_or_else(|| CommonError::Conflict("the official server pack must be downloaded manually".into()))?;
		task.progress(0.1, "Downloading server pack");
		let id = new_id();
		let archive_file = archive_path(&self.paths.cache_dir, &id)?;
		let folder = Unfinished::new(archive_file.parent().unwrap_or(&archive_file));
		let checksums = Checksums { sha1: pack.sha1.as_deref(), sha256: pack.sha256.as_deref() };
		http::download_to(&self.http, url, &archive_file, checksums).await?;
		task.progress(0.8, "Checking the server pack");
		let checked = archive_file.clone();
		let (report, bootstrap) = archive::blocking(move || {
			let mut zip = archive::open_file(&checked)?;
			let report = zip_report(&mut zip);
			let bootstrap = is_bootstrapper(&zip, report.as_ref());
			Ok((report, bootstrap))
		})
		.await?;
		let name = provider.project(project_id).await?.name;
		let (mc_version, loader) = software_of(provider, project_id, version_id, &pack).await?;
		let server = PreparedServer {
			owner_id: owner,
			platform: platform as u8,
			project_id: project_id.to_owned(),
			version_id: version_id.to_owned(),
			name,
			mc_version,
			loader,
			bootstrap,
			report,
			prepared_at: now(),
		};
		save_prepared(&self.paths.cache_dir, &id, &server).await?;
		folder.keep();
		Ok((id, server))
	}

	#[allow(clippy::too_many_arguments)]
	async fn install_bootstrap(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		request: &ModpackRequest,
		server: &PreparedServer,
		archive_file: PathBuf,
		progress: Progress,
		task: &TaskHandle,
	) -> Result<Value> {
		let provider = self.provider(request.platform)?;
		let loader = server
			.loader
			.as_deref()
			.and_then(|name| name.parse::<Loader>().ok())
			.ok_or_else(|| CommonError::Conflict("the server pack does not name a mod loader".into()))?;
		let mc_version = server
			.mc_version
			.clone()
			.ok_or_else(|| CommonError::Conflict("the server pack does not name a Minecraft version".into()))?;
		let name = request
			.name
			.clone()
			.filter(|name| !name.trim().is_empty())
			.unwrap_or_else(|| server.name.clone());
		task.progress(0.1, "Creating instance");
		let (instance, mut tracked) = self
			.create_tracked(
				instances,
				CreateInstance {
					name,
					slug: None,
					accept_eula: request.accept_eula,
					loader,
					mc_version,
					loader_version: None,
					java_runtime_id: None,
					java_component: None,
					port: None,
					upnp_enabled: None,
					imported: true,
					defer_install: true,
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
		self.advance(instances, &mut tracked, &instance.directory, Some(&archive_file), task).await?;
		self.settle(&tracked).await?;
		Ok(json!({
			"instance_id": instance.id,
			"installed": installed_jars(&instance.directory),
			"failed": [],
			"warnings": warnings,
		}))
	}

	async fn install_standard(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		request: &ModpackRequest,
		archive_file: PathBuf,
		progress: Progress,
		task: &TaskHandle,
	) -> Result<Value> {
		let provider = self.provider(request.platform)?;
		task.progress(0.02, "Reading modpack metadata");
		let staged = self.download_pack(request.platform, &request.project_id, &request.version_id).await?;
		let pack = parse_pack(request.platform, staged.path().to_owned()).await?;
		drop(staged);
		let server_zip = archive_file.clone();
		let own_launcher = archive::blocking(move || Ok(launcher::of_zip(&mut archive::open_file(&server_zip)?))).await?;
		let java_component = own_launcher
			.as_ref()
			.and_then(|launcher| launcher.java_major)
			.map(|major| obsidian_java::component_for_major(major).to_owned());
		let name = request
			.name
			.clone()
			.filter(|name| !name.trim().is_empty())
			.unwrap_or(pack.name);
		task.progress(0.1, "Creating instance");
		let (instance, mut tracked) = self
			.create_tracked(
				instances,
				CreateInstance {
					name,
					slug: None,
					accept_eula: request.accept_eula,
					loader: pack.loader,
					mc_version: pack.mc_version,
					loader_version: pack.loader_version,
					java_runtime_id: None,
					java_component,
					port: None,
					upnp_enabled: None,
					imported: own_launcher.is_some(),
					defer_install: true,
				},
				owner,
				task,
				(request.platform, &request.project_id, &request.version_id),
				progress,
			)
			.await?;
		let mut warnings = self
			.apply_branding(instances, instance.id, provider.as_ref(), &request.project_id)
			.await;
		if let Some(launcher) = &own_launcher {
			warnings.push(format!("This pack starts through its own launcher, {}, so its server files were used as shipped.", launcher.jar));
		}
		let installed = self.advance(instances, &mut tracked, &instance.directory, Some(&archive_file), task).await?;
		self.settle(&tracked).await?;
		Ok(json!({ "instance_id": instance.id, "installed": installed, "failed": [], "warnings": warnings }))
	}

	pub(super) async fn register_standard_pack(
		&self,
		instance_id: i64,
		directory: &Path,
		archive_file: PathBuf,
		task: &TaskHandle,
	) -> Result<usize> {
		let target = directory.to_path_buf();
		let (written, own_launcher) = archive::on_task(task, 0.2, 0.55, move |progress| {
			let own_launcher = launcher::of_zip(&mut archive::open_file(&archive_file)?);
			let written =
				archive::extract_server_pack(archive::file_reader(&archive_file)?, &target, own_launcher.is_some(), Some(progress))?;
			Ok((written, own_launcher))
		})
		.await?;
		if let Some(launcher) = own_launcher {
			obsidian_loaders::import::write_launch_override(directory, &launcher.args).await?;
		}
		let mut installed = 0;
		for relative in written.iter().filter(|path| is_pack_mod(path)) {
			self.register_pack_mod(instance_id, relative, None, &directory.join(relative)).await?;
			installed += 1;
		}
		if installed == 0 {
			return Err(CommonError::Conflict(
				"this server pack has no mods or plugins, so it may need its own installer".into(),
			));
		}
		Ok(installed)
	}
}

async fn software_of(
	provider: &dyn ContentPlatform,
	project_id: &str,
	version_id: &str,
	pack: &ProjectVersion,
) -> Result<(Option<String>, Option<String>)> {
	let (mc_version, loader) = software_fields(&pack.mc_versions, &pack.loaders);
	if mc_version.is_some() && loader.is_some() {
		return Ok((mc_version, loader));
	}
	let main = provider.version(project_id, version_id).await?;
	let (main_mc, main_loader) = software_fields(&main.mc_versions, &main.loaders);
	Ok((mc_version.or(main_mc), loader.or(main_loader)))
}

fn software_fields(mc_versions: &[String], loaders: &[String]) -> (Option<String>, Option<String>) {
	let loader = loaders
		.iter()
		.find_map(|name| loader_named(name))
		.map(|loader| loader.to_string());
	(mc_versions.first().cloned(), loader)
}

fn installed_jars(directory: &Path) -> usize {
	["mods", "plugins"]
		.iter()
		.filter_map(|folder| std::fs::read_dir(directory.join(folder)).ok())
		.flatten()
		.filter_map(|entry| entry.ok())
		.filter(|entry| entry.path().extension().is_some_and(|extension| extension.eq_ignore_ascii_case("jar")))
		.count()
}

fn is_pack_mod(relative: &str) -> bool {
	let mut parts = relative.split('/');
	matches!(parts.next(), Some("mods" | "plugins")) && parts.next().is_some() && parts.next().is_none() && relative.ends_with(".jar")
}
