use std::collections::hash_map::Entry;
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, InstanceId, Loader, Result, TaskHandle, ensure_room};
use obsidian_loaders::{InstallRequest, LaunchSpec};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::oneshot;

use crate::manager::InstanceManager;
use crate::model::Instance;

const LAUNCH_FILE: &str = "launch.json";
const LEGACY_NOGUI: &str = "nogui";
const MIB: u64 = 1024 * 1024;

pub(crate) type InstallOutcome = oneshot::Receiver<Result<()>>;

/// What an install writes into the server folder beyond the jars it downloads. Forge installers unpack their libraries there.
fn install_footprint(loader: Loader) -> u64 {
	match loader {
		Loader::Forge | Loader::NeoForge => 512 * MIB,
		Loader::Bedrock => 384 * MIB,
		_ => 64 * MIB,
	}
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct LaunchFile {
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub program: Option<String>,
	pub args: Vec<String>,
}

impl InstanceManager {
	pub async fn reinstall(&self, id: InstanceId) -> Result<()> {
		let instance = self.get(id).await?;
		self.spawn_install(instance).map(drop)
	}

	pub async fn install_and_wait(&self, id: InstanceId) -> Result<()> {
		let instance = self.get(id).await?;
		let outcome = self.spawn_install(instance)?;
		let _cancel = CancelInstall { manager: self, id };
		outcome.await.map_err(|_| CommonError::Other("the install task ended without a result".into()))?
	}

	async fn install_imported(&self, instance: &Instance, java: &Path, task: &TaskHandle) -> Result<LaunchSpec> {
		let directory = &instance.directory;
		if let Some(digest) = obsidian_loaders::import::directory_digest(directory)? {
			if instance.script_ack_digest.as_deref() != Some(digest.as_str()) {
				return Err(CommonError::Conflict(
					"this server's install script was not acknowledged, or it changed since it was".into(),
				));
			}
			task.progress(0.05, "Running install script");
			obsidian_loaders::import::run_script(directory, java, task).await?;
		}
		obsidian_loaders::import::run_installers(directory, java, task).await?;
		obsidian_loaders::accept_eula(directory).await?;
		if let Some(launch) = obsidian_loaders::import::read_launch_override(directory).await? {
			return Ok(launch);
		}
		if let Some(launch) = obsidian_loaders::import::detect_launch(directory).await? {
			return Ok(launch);
		}
		let request = InstallRequest {
			mc_version: instance.mc_version.clone(),
			loader_version: instance.loader_version.clone(),
			instance_dir: directory.clone(),
			java: java.to_path_buf(),
			cache_dir: self.paths.cache_dir.clone(),
			accept_eula: true,
		};
		obsidian_loaders::loader(instance.loader).install(&request, task).await
	}

	pub(crate) fn spawn_install(&self, instance: Instance) -> Result<InstallOutcome> {
		match self.installing().entry(instance.id) {
			Entry::Occupied(_) => return Err(CommonError::Conflict("the server is already installing".into())),
			Entry::Vacant(slot) => slot.insert(None),
		};
		if let Err(error) = self.ensure_installable(instance.id) {
			self.installing().remove(&instance.id);
			return Err(error);
		}
		self.publish_install_state(instance.id);
		let task = self.tasks.create(
			"instance.install",
			format!("Installing {}", instance.name),
			Some(instance.owner_id),
		);
		self.installing().insert(instance.id, Some(task.clone()));
		let manager = self.clone();
		let (done, outcome) = oneshot::channel();
		tokio::spawn(async move {
			let id = instance.id;
			let result = task.cancellable(manager.install(&instance, &task)).await;
			manager.installing().remove(&id);
			manager.publish_install_state(id);
			match &result {
				Ok(()) => task.finish(json!({ "instance_id": id })),
				Err(CommonError::Cancelled) => task.fail(CommonError::Cancelled),
				Err(error) => {
					tracing::error!(%error, instance = id, "server installation failed");
					task.fail(error);
				}
			}
			let _ = done.send(result);
		});
		Ok(outcome)
	}

	fn publish_install_state(&self, id: InstanceId) {
		self.publish_status(id, &self.current_status(id));
	}

	async fn install(&self, instance: &Instance, task: &TaskHandle) -> Result<()> {
		ensure_room(&instance.directory, install_footprint(instance.loader), "installing this server")?;
		let launch = if instance.loader.is_bedrock() {
			self.install_bedrock(instance, task).await?
		} else {
			self.install_java_server(instance, task).await?
		};
		self.sync_port_config(instance).await?;
		let file = LaunchFile { program: launch.program, args: launch.args };
		tokio::fs::write(instance.directory.join(LAUNCH_FILE), serde_json::to_vec_pretty(&file)?).await?;
		self.record_minecraft_version(instance, &file.args).await
	}

	async fn install_bedrock(&self, instance: &Instance, task: &TaskHandle) -> Result<LaunchSpec> {
		if instance.imported {
			return Err(CommonError::Invalid("imported servers run on Java; create a Bedrock server instead".into()));
		}
		task.progress(0.05, "Installing server files");
		let request = InstallRequest {
			mc_version: instance.mc_version.clone(),
			loader_version: None,
			instance_dir: instance.directory.clone(),
			java: PathBuf::new(),
			cache_dir: self.paths.cache_dir.clone(),
			accept_eula: true,
		};
		obsidian_loaders::loader(Loader::Bedrock).install(&request, task).await
	}

	async fn install_java_server(&self, instance: &Instance, task: &TaskHandle) -> Result<LaunchSpec> {
		if !instance.imported
			&& let Some(reason) = obsidian_loaders::loader(instance.loader).unavailable(&instance.mc_version).await?
		{
			return Err(CommonError::Unavailable(reason));
		}
		task.progress(0.02, "Resolving Java runtime");
		let runtime = self.resolve_java(instance).await?;
		if instance.java_runtime_id != Some(runtime.id) {
			sqlx::query("UPDATE instances SET java_runtime_id = ? WHERE id = ?")
				.bind(runtime.id)
				.bind(instance.id)
				.execute(self.db.pool())
				.await?;
		}
		Ok(if instance.imported {
			self.install_imported(instance, &runtime.path, task).await?
		} else {
			task.progress(0.05, "Installing server files");
			let request = InstallRequest {
				mc_version: instance.mc_version.clone(),
				loader_version: instance.loader_version.clone(),
				instance_dir: instance.directory.clone(),
				java: runtime.path,
				cache_dir: self.paths.cache_dir.clone(),
				accept_eula: true,
			};
			obsidian_loaders::loader(instance.loader).install(&request, task).await?
		})
	}

	async fn record_minecraft_version(&self, instance: &Instance, args: &[String]) -> Result<()> {
		let Some(jar) = launch_jar(args) else {
			return Ok(());
		};
		let jar_path = instance.directory.join(jar).to_string_lossy().into_owned();
		sqlx::query(
			"INSERT INTO minecraft_versions (loader, mc_version, loader_version, jar_path) VALUES (?, ?, ?, ?) \
			 ON CONFLICT (loader, mc_version, loader_version) DO UPDATE SET jar_path = excluded.jar_path, installed_at = unixepoch()",
		)
		.bind(instance.loader.to_string())
		.bind(&instance.mc_version)
		.bind(instance.loader_version.as_deref().unwrap_or(""))
		.bind(jar_path)
		.execute(self.db.pool())
		.await?;
		Ok(())
	}
}

fn launch_jar(args: &[String]) -> Option<&str> {
	args.iter()
		.position(|arg| arg == "-jar")
		.and_then(|i| args.get(i + 1))
		.map(String::as_str)
		.or_else(|| args.iter().find_map(|arg| arg.strip_prefix('@')))
}

/// Whether the files in `dir` can start the server as they are, so no loader install is needed.
pub fn is_installed(dir: &Path) -> bool {
	dir.join(LAUNCH_FILE).is_file()
}

pub(crate) async fn load_launch(dir: &Path) -> Result<LaunchFile> {
	let bytes = tokio::fs::read(dir.join(LAUNCH_FILE))
		.await
		.map_err(|_| CommonError::Invalid("the server is not installed yet".into()))?;
	let mut launch = serde_json::from_slice::<LaunchFile>(&bytes)?;
	launch.args.retain(|arg| arg != LEGACY_NOGUI);
	Ok(launch)
}

/// An install runs as its own task, so whoever waits for it has to stop it when they are cancelled.
struct CancelInstall<'a> {
	manager: &'a InstanceManager,
	id: InstanceId,
}

impl Drop for CancelInstall<'_> {
	fn drop(&mut self) {
		if let Some(Some(install)) = self.manager.installing().get(&self.id) {
			install.cancel();
		}
	}
}

#[cfg(test)]
mod tests {
	use super::launch_jar;

	fn args(list: &[&str]) -> Vec<String> {
		list.iter().map(|s| (*s).to_owned()).collect()
	}

	#[test]
	fn finds_jar_or_args_file() {
		assert_eq!(launch_jar(&args(&["-jar", "server.jar", "nogui"])), Some("server.jar"));
		assert_eq!(launch_jar(&args(&["@libraries/x/unix_args.txt", "nogui"])), Some("libraries/x/unix_args.txt"));
		assert_eq!(launch_jar(&args(&["nogui"])), None);
	}
}
