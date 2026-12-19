use obsidian_backups::{ArchivedServer, BackupStore};
use obsidian_common::{CommonError, Loader, Result, TaskHandle, UserId};
use obsidian_instances::{CreateInstance, InstanceManager, Operation, UpdateInstance};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

/// Turns a snapshot of a deleted server into a new server. Anything left empty comes from the deleted server's record.
#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct RecoverRequest {
	pub name: Option<String>,
	pub loader: Option<String>,
	pub mc_version: Option<String>,
	pub loader_version: Option<String>,
	#[serde(default)]
	pub accept_eula: bool,
}

pub struct Recovery {
	key: String,
	snapshot: String,
	create: CreateInstance,
	settings: UpdateInstance,
}

impl Recovery {
	pub fn name(&self) -> &str {
		&self.create.name
	}
}

pub fn plan(archived: &ArchivedServer, snapshot: &str, request: RecoverRequest) -> Result<Recovery> {
	if !request.accept_eula {
		return Err(CommonError::Invalid("the Minecraft EULA must be accepted to create a server".into()));
	}
	match archived.snapshots.iter().find(|info| info.id == snapshot) {
		None => return Err(CommonError::NotFound(format!("snapshot {snapshot}"))),
		Some(info) if info.damaged => return Err(CommonError::Conflict("this snapshot is damaged and cannot be restored".into())),
		Some(_) => {}
	}
	let record = archived.server.clone().unwrap_or_default();
	let loader_name = text_or(request.loader, record.loader)
		.ok_or_else(|| CommonError::Conflict("choose the server type for this server".into()))?;
	let loader: Loader =
		loader_name.parse().map_err(|_| CommonError::Invalid(format!("unknown server type {loader_name}")))?;
	let mc_version = text_or(request.mc_version, record.mc_version)
		.ok_or_else(|| CommonError::Conflict("choose the Minecraft version for this server".into()))?;
	obsidian_loaders::validate_version(&mc_version)?;
	let loader_version = text_or(request.loader_version, record.loader_version);
	if let Some(version) = &loader_version {
		obsidian_loaders::validate_version(version)?;
	}
	let name = text_or(request.name, Some(record.name)).unwrap_or_else(|| format!("Server {}", archived.instance_id));
	Ok(Recovery {
		key: archived.key.clone(),
		snapshot: snapshot.to_owned(),
		create: CreateInstance {
			name,
			slug: None,
			loader,
			mc_version,
			loader_version,
			java_runtime_id: None,
			java_component: None,
			port: None,
			upnp_enabled: None,
			accept_eula: true,
			imported: record.imported,
			defer_install: true,
		},
		settings: UpdateInstance {
			jvm_args: record.jvm_args,
			minecraft_args: record.minecraft_args,
			memory_min_mb: record.memory_min_mb,
			memory_max_mb: record.memory_max_mb,
			..UpdateInstance::default()
		},
	})
}

pub async fn run(instances: &InstanceManager, backups: &BackupStore, task: &TaskHandle, owner: UserId, recovery: Recovery) {
	match task.cancellable(recover(instances, backups, task, owner, recovery)).await {
		Ok(result) => task.finish(result),
		Err(error) => {
			if let Some(id) = task.created()
				&& let Err(error) = instances.discard(id).await
			{
				tracing::warn!(%error, instance = id, "could not remove the server of a failed backup restore");
			}
			task.fail(error);
		}
	}
}

async fn recover(
	instances: &InstanceManager,
	backups: &BackupStore,
	task: &TaskHandle,
	owner: UserId,
	recovery: Recovery,
) -> Result<Value> {
	let Recovery { key, snapshot, create, settings } = recovery;
	let (loader, imported) = (create.loader, create.imported);
	task.progress(0.0, "Creating the server");
	let instance = task
		.shield(async {
			let instance = instances.create(create, owner).await?;
			task.set_created(instance.id);
			Ok::<_, CommonError>(instance)
		})
		.await?;
	task.shield(async {
		let _restoring = instances.begin_operation(instance.id, Operation::Restore)?;
		backups.restore_deleted(&key, &snapshot, instance.directory.clone(), task).await
	})
	.await?;
	instances.update(instance.id, settings).await?;
	if loader != Loader::Custom && !imported && !obsidian_instances::is_installed(&instance.directory) {
		task.progress(0.0, "Installing server files");
		instances.install_and_wait(instance.id).await?;
	}
	Ok(json!({ "instance_id": instance.id }))
}

fn text_or(first: Option<String>, second: Option<String>) -> Option<String> {
	[first, second].into_iter().flatten().map(|text| text.trim().to_owned()).find(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
	use chrono::Utc;
	use obsidian_backups::{ServerRecord, SnapshotInfo};

	use super::*;

	fn archived(server: Option<ServerRecord>) -> ArchivedServer {
		let snapshot = |id: &str, damaged| SnapshotInfo {
			id: id.into(),
			label: "manual".into(),
			file_count: 1,
			size_bytes: 1,
			created_at: Utc::now(),
			damaged,
			locked: false,
		};
		ArchivedServer {
			key: "7-20261218000000".into(),
			instance_id: 7,
			deleted_at: Utc::now(),
			server,
			snapshots: vec![snapshot("good", false), snapshot("bad", true)],
			stored_bytes: 1,
		}
	}

	fn request() -> RecoverRequest {
		RecoverRequest { accept_eula: true, ..RecoverRequest::default() }
	}

	#[test]
	fn the_record_fills_what_the_request_leaves_out() {
		let record = ServerRecord {
			name: "Survival".into(),
			loader: Some("fabric".into()),
			mc_version: Some("1.21.4".into()),
			memory_max_mb: Some(6144),
			..ServerRecord::default()
		};
		let plan = plan(&archived(Some(record)), "good", RecoverRequest { name: Some(" ".into()), ..request() }).unwrap();
		assert_eq!(plan.name(), "Survival");
		assert_eq!(plan.create.loader, Loader::Fabric);
		assert_eq!(plan.settings.memory_max_mb, Some(6144));
		let renamed = plan_named(Some("Copy"));
		assert_eq!(renamed.name(), "Copy");
	}

	fn plan_named(name: Option<&str>) -> Recovery {
		let request = RecoverRequest {
			name: name.map(str::to_owned),
			loader: Some("paper".into()),
			mc_version: Some("1.21.4".into()),
			..request()
		};
		plan(&archived(None), "good", request).unwrap()
	}

	#[test]
	fn missing_details_and_bad_snapshots_are_refused() {
		assert!(plan(&archived(None), "good", request()).is_err(), "an old set needs the type and version");
		assert_eq!(plan_named(None).name(), "Server 7");
		let unaccepted = RecoverRequest { accept_eula: false, ..request() };
		assert!(plan(&archived(None), "good", unaccepted).is_err());
		let full = || RecoverRequest { loader: Some("vanilla".into()), mc_version: Some("1.21.4".into()), ..request() };
		assert!(plan(&archived(None), "bad", full()).is_err());
		assert!(plan(&archived(None), "missing", full()).is_err());
		let bad_version = RecoverRequest { mc_version: Some("1.21 && rm".into()), ..full() };
		assert!(plan(&archived(None), "good", bad_version).is_err());
	}
}
