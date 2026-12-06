use std::path::{Path, PathBuf};
use std::sync::Arc;

use obsidian_common::{CommonError, Loader, Result, TaskHandle, UserId};
use obsidian_instances::{CreateInstance, InstanceManager};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

use super::analyze::{ImportAnalysis, analyze_zip};
use super::draft::{create_draft, discard_draft, draft_dir, zip_path};
use crate::archive;
use crate::manager::ContentManager;

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct ImportRequest {
	pub name: Option<String>,
	pub mc_version: Option<String>,
	pub loader: Option<String>,
	pub loader_version: Option<String>,
	pub launch_index: Option<usize>,
	#[serde(default)]
	pub accept_eula: bool,
	pub script_ack: Option<String>,
}

impl ContentManager {
	pub async fn create_import_draft(&self, owner: UserId) -> Result<String> {
		create_draft(&self.paths.cache_dir, owner).await
	}

	pub async fn import_draft_dir(&self, owner: UserId, id: &str) -> Result<PathBuf> {
		draft_dir(&self.paths.cache_dir, id, owner).await
	}

	pub async fn import_zip_path(&self, owner: UserId, id: &str) -> Result<PathBuf> {
		Ok(zip_path(&draft_dir(&self.paths.cache_dir, id, owner).await?))
	}

	pub async fn analyze_import(&self, owner: UserId, id: &str) -> Result<ImportAnalysis> {
		let dir = draft_dir(&self.paths.cache_dir, id, owner).await?;
		let bytes = Arc::new(read_zip(&dir).await?);
		let draft = id.to_owned();
		tokio::task::spawn_blocking(move || analyze_zip(&bytes, &draft))
			.await
			.map_err(|error| CommonError::Other(error.to_string()))?
	}

	pub async fn discard_import(&self, owner: UserId, id: &str) -> Result<()> {
		discard_draft(&self.paths.cache_dir, id, owner).await
	}

	pub fn start_import(
		&self,
		instances: Arc<InstanceManager>,
		owner: UserId,
		id: String,
		request: ImportRequest,
	) -> Result<u64> {
		if !request.accept_eula {
			return Err(CommonError::Invalid("the Minecraft EULA must be accepted to create a server".into()));
		}
		let title = request.name.as_deref().unwrap_or("imported server").trim().to_owned();
		let task = self.tasks.create("serverimport.create", format!("Importing {title}"), Some(owner));
		let task_id = task.id();
		let manager = self.clone();
		tokio::spawn(async move {
			match manager.run_import(&instances, owner, &id, request, &task).await {
				Ok(result) => task.finish(result),
				Err(error) => task.fail(error),
			}
		});
		Ok(task_id)
	}

	async fn run_import(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		id: &str,
		request: ImportRequest,
		task: &TaskHandle,
	) -> Result<Value> {
		task.progress(0.02, "Reading the server zip");
		let dir = draft_dir(&self.paths.cache_dir, id, owner).await?;
		let bytes = Arc::new(read_zip(&dir).await?);
		let draft = id.to_owned();
		let analysis = {
			let bytes = Arc::clone(&bytes);
			tokio::task::spawn_blocking(move || analyze_zip(&bytes, &draft))
				.await
				.map_err(|error| CommonError::Other(error.to_string()))??
		};
		let name = text_or(request.name.as_deref(), analysis.name.as_deref()).unwrap_or_else(|| "Imported server".to_owned());
		let mc_version = text_or(request.mc_version.as_deref(), analysis.mc_version.as_deref())
			.ok_or_else(|| CommonError::Conflict("choose the Minecraft version for this server".into()))?;
		obsidian_loaders::validate_version(&mc_version)?;
		let loader_name = text_or(request.loader.as_deref(), analysis.loader.as_deref())
			.ok_or_else(|| CommonError::Conflict("choose the mod loader for this server".into()))?;
		let loader: Loader = loader_name
			.parse()
			.map_err(|_| CommonError::Invalid(format!("unknown mod loader {loader_name}")))?;
		let digest = match analysis.report.as_ref().filter(|_| analysis.bootstrap) {
			Some(report) => {
				if request.script_ack.as_deref() != Some(report.digest.as_str()) {
					return Err(CommonError::Conflict(
						"acknowledge this server's install script before importing it".into(),
					));
				}
				Some(report.digest.clone())
			}
			None => None,
		};
		let launch = launch_arguments(&analysis, request.launch_index)?;

		task.progress(0.1, "Creating instance");
		let instance = instances
			.create(
				CreateInstance {
					name,
					loader,
					mc_version,
					loader_version: text_or(request.loader_version.as_deref(), None),
					java_runtime_id: None,
					java_component: None,
					port: None,
					upnp_enabled: None,
					accept_eula: true,
					imported: true,
					defer_install: true,
				},
				owner,
			)
			.await?;
		let (instance_id, directory) = (instance.id, instance.directory);
		if let Some(digest) = &digest {
			instances.acknowledge_scripts(instance_id, digest, owner).await?;
		}
		task.progress(0.2, "Extracting server files");
		let target = directory.clone();
		tokio::task::spawn_blocking(move || archive::extract_all(&bytes, &target))
			.await
			.map_err(|error| CommonError::Other(error.to_string()))??;
		if let Some(args) = &launch {
			obsidian_loaders::import::write_launch_override(&directory, args).await?;
		}
		task.progress(0.3, "Installing server");
		instances.install_and_wait(instance_id).await?;
		self.refresh(instance_id).await?;
		discard_draft(&self.paths.cache_dir, id, owner).await?;
		Ok(json!({ "instance_id": instance_id }))
	}
}

fn launch_arguments(analysis: &ImportAnalysis, index: Option<usize>) -> Result<Option<Vec<String>>> {
	if analysis.bootstrap || analysis.launch_candidates.is_empty() {
		return Ok(None);
	}
	let index = match index {
		Some(index) => index,
		None if analysis.launch_candidates.len() == 1 => 0,
		None => return Err(CommonError::Conflict("choose the server launch file".into())),
	};
	analysis
		.launch_candidates
		.get(index)
		.map(|candidate| Some(candidate.args.clone()))
		.ok_or_else(|| CommonError::Invalid("the chosen launch file does not exist in this zip".into()))
}

fn text_or(first: Option<&str>, second: Option<&str>) -> Option<String> {
	first
		.map(str::trim)
		.filter(|text| !text.is_empty())
		.or_else(|| second.map(str::trim).filter(|text| !text.is_empty()))
		.map(str::to_owned)
}

async fn read_zip(dir: &Path) -> Result<Vec<u8>> {
	tokio::fs::read(zip_path(dir))
		.await
		.map_err(|_| CommonError::Conflict("upload the server zip first".into()))
}
