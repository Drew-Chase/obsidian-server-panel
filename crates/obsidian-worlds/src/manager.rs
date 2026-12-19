use std::path::{Path, PathBuf};
use std::sync::Arc;

use obsidian_backups::{BackupStore, OverLimit, SnapshotInfo};
use obsidian_common::{CommonError, EventBus, InstanceId, Result, TaskHandle, TaskRegistry, UserId};
use obsidian_instances::{InstanceManager, Operation, OperationLock, read_server_properties};
use serde_json::json;

use crate::model::{WorldList, WorldOutcome};
use crate::name::{LEVEL_SEED_KEY, folder_names, level_name, normalize_seed, validate_name};
use crate::{apply, scan};

/// A change to the worlds of a stopped server. Every change can take a backup first.
#[derive(Debug, Clone)]
pub enum WorldChange {
	/// Unpacks an uploaded zip into a new world folder.
	Import { archive: PathBuf, name: String, replace: bool, activate: bool },
	/// Deletes the active world so the server generates it again from `seed`.
	Reset { seed: String },
	/// Selects a world that does not exist yet, so the server generates it from `seed`.
	Create { name: String, seed: String },
	Activate { name: String },
	Delete { name: String },
}

impl WorldChange {
	fn title(&self) -> String {
		match self {
			Self::Import { name, .. } => format!("Import world {name}"),
			Self::Reset { .. } => "Reset world".to_owned(),
			Self::Create { name, .. } => format!("Create world {name}"),
			Self::Activate { name } => format!("Switch to world {name}"),
			Self::Delete { name } => format!("Delete world {name}"),
		}
	}

	fn backup_label(&self, active: &str) -> String {
		match self {
			Self::Import { name, .. } => format!("Before importing world {name}"),
			Self::Reset { .. } => format!("Before resetting world {active}"),
			Self::Create { name, .. } => format!("Before creating world {name}"),
			Self::Activate { name } => format!("Before switching to world {name}"),
			Self::Delete { name } => format!("Before deleting world {name}"),
		}
	}
}

/// A change that passed its checks and holds the server until it has run.
pub struct PendingChange {
	instance_id: InstanceId,
	change: WorldChange,
	active: String,
	task: TaskHandle,
	_lock: OperationLock,
}

impl PendingChange {
	pub fn task_id(&self) -> u64 {
		self.task.id()
	}
}

pub struct WorldManager {
	instances: Arc<InstanceManager>,
	backups: Arc<BackupStore>,
	tasks: TaskRegistry,
	bus: EventBus,
}

impl WorldManager {
	pub fn new(instances: Arc<InstanceManager>, backups: Arc<BackupStore>, tasks: TaskRegistry, bus: EventBus) -> Self {
		Self { instances, backups, tasks, bus }
	}

	/// Bedrock Dedicated Server keeps LevelDB worlds under `worlds/`, which these tools do not read.
	async fn java_server(&self, id: InstanceId) -> Result<()> {
		if self.instances.get(id).await?.loader.is_bedrock() {
			return Err(CommonError::Invalid("world management covers Java Edition worlds; manage a Bedrock world in the Files section".into()));
		}
		Ok(())
	}

	pub async fn list(&self, id: InstanceId) -> Result<WorldList> {
		self.java_server(id).await?;
		let dir = self.instances.instance_dir(id);
		let properties = read_server_properties(&dir).await?;
		let active = level_name(&properties);
		let seed = properties.get(LEVEL_SEED_KEY).cloned().unwrap_or_default();
		let scan_active = active.clone();
		let worlds = blocking(move || scan::worlds(&dir, &scan_active)).await?;
		Ok(WorldList {
			active_exists: worlds.iter().any(|world| world.active),
			active,
			seed,
			worlds,
		})
	}

	/// The folders of a world, for a download.
	pub async fn folders(&self, id: InstanceId, name: &str) -> Result<Vec<PathBuf>> {
		self.java_server(id).await?;
		let dir = self.instances.instance_dir(id);
		let world = name.to_owned();
		blocking(move || {
			if !scan::is_world(&dir, &world) {
				return Err(not_found(&world));
			}
			Ok(scan::existing_folders(&dir, &world).into_iter().map(|folder| dir.join(folder)).collect())
		})
		.await
	}

	/// Checks the change against the server and holds the server for it. The work starts with [`WorldManager::run`].
	pub async fn begin(&self, id: InstanceId, change: WorldChange, owner: Option<UserId>) -> Result<PendingChange> {
		self.java_server(id).await?;
		let lock = self.instances.begin_operation(id, Operation::World)?;
		let dir = self.instances.instance_dir(id);
		let active = level_name(&read_server_properties(&dir).await?);
		let change = check(&dir, &active, change).await?;
		let task = self.tasks.create("world", change.title(), owner);
		Ok(PendingChange { instance_id: id, change, active, task, _lock: lock })
	}

	pub async fn run(&self, pending: PendingChange, backup: bool) -> Result<WorldOutcome> {
		let outcome = self.execute(&pending, backup).await;
		match &outcome {
			Ok(outcome) => pending.task.finish(json!(outcome)),
			Err(error) => {
				tracing::error!(%error, instance = pending.instance_id, "world change failed");
				pending.task.fail(error);
			}
		}
		outcome
	}

	async fn execute(&self, pending: &PendingChange, backup: bool) -> Result<WorldOutcome> {
		let snapshot = if backup { Some(self.backup(pending).await?) } else { None };
		let dir = self.instances.instance_dir(pending.instance_id);
		let mut outcome = apply::apply(&dir, &pending.active, &pending.change, &pending.task).await?;
		outcome.snapshot = snapshot;
		Ok(outcome)
	}

	async fn backup(&self, pending: &PendingChange) -> Result<SnapshotInfo> {
		let id = pending.instance_id;
		pending.task.progress(0.0, "Backing up the server");
		let info = {
			let _files = self.backups.exclusive(id).await;
			let label = pending.change.backup_label(&pending.active);
			self.backups.snapshot(id, self.instances.instance_dir(id), &label, OverLimit::Refuse, &pending.task).await?
		};
		self.bus.publish(
			format!("instance.{id}.backups"),
			json!({ "instance_id": id, "status": "finished", "snapshot": info }),
		);
		Ok(info)
	}
}

pub(crate) async fn check(dir: &Path, active: &str, change: WorldChange) -> Result<WorldChange> {
	let probe_dir = dir.to_path_buf();
	let probe = change.clone();
	let active = active.to_owned();
	blocking(move || {
		match &probe {
			WorldChange::Import { archive, name, replace, .. } => {
				validate_name(name)?;
				if !archive.is_file() {
					return Err(CommonError::NotFound("the upload is missing; upload the world again".into()));
				}
				if *replace && scan::is_world(&probe_dir, name) {
					return Ok(());
				}
				ensure_unused(&probe_dir, name)?;
			}
			WorldChange::Create { name, seed } => {
				validate_name(name)?;
				normalize_seed(seed)?;
				ensure_unused(&probe_dir, name)?;
			}
			WorldChange::Reset { seed } => {
				normalize_seed(seed)?;
				if !scan::is_plain(&active) {
					return Err(CommonError::Invalid(format!("level-name `{active}` is not a folder of this server, so it cannot be reset")));
				}
				if std::fs::symlink_metadata(probe_dir.join(&active)).is_ok() && !scan::has_level(&probe_dir, &active) {
					return Err(CommonError::Conflict(format!(
						"`{active}` has no level.dat, so it is not reset; fix level-name in Properties or clean it up in Files"
					)));
				}
			}
			WorldChange::Activate { name } => {
				if !scan::is_world(&probe_dir, name) {
					return Err(not_found(name));
				}
				if *name == active {
					return Err(CommonError::Conflict(format!("the server already loads {name}")));
				}
			}
			WorldChange::Delete { name } => {
				if !scan::is_world(&probe_dir, name) {
					return Err(not_found(name));
				}
				if *name == active {
					return Err(CommonError::Conflict("switch to another world or reset this one instead of deleting it".into()));
				}
			}
		}
		Ok(())
	})
	.await?;
	Ok(change)
}

fn ensure_unused(dir: &Path, name: &str) -> Result<()> {
	match folder_names(name).iter().find(|folder| std::fs::symlink_metadata(dir.join(folder)).is_ok()) {
		Some(taken) => Err(CommonError::Conflict(format!("the server already has a folder named {taken}"))),
		None => Ok(()),
	}
}

fn not_found(name: &str) -> CommonError {
	CommonError::NotFound(format!("there is no world named {name}"))
}

pub(crate) async fn blocking<T, F>(work: F) -> Result<T>
where
	F: FnOnce() -> Result<T> + Send + 'static,
	T: Send + 'static,
{
	tokio::task::spawn_blocking(work)
		.await
		.map_err(|error| CommonError::Other(format!("world task panicked: {error}")))?
}
