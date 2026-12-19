//! The background work behind clones and templates. Each run is one task; a failed or cancelled run removes the
//! server it was creating.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::PathBuf;

use obsidian_common::{CommonError, Loader, Result, TaskHandle, UserId};
use obsidian_content::PortableContent;
use obsidian_instances::{CreateInstance, Instance, Operation, OperationLock, UpdateInstance};
use serde_json::{Value, json};

use crate::filter::{CopyKind, excludes};
use crate::manager::{PendingClone, PendingCreate, PendingSave, TemplateManager};
use crate::store::{self, NewTemplate};

struct Blueprint {
	create: CreateInstance,
	settings: UpdateInstance,
	content: Vec<PortableContent>,
}

impl TemplateManager {
	pub async fn run_clone(&self, pending: PendingClone) {
		let task = pending.task.clone();
		let outcome = task.cancellable(self.clone_server(pending)).await;
		self.settle(&task, outcome).await;
	}

	pub async fn run_save(&self, pending: PendingSave) {
		let task = pending.task.clone();
		match task.cancellable(self.save(pending)).await {
			Ok(result) => task.finish(result),
			Err(error) => task.fail(error),
		}
	}

	pub async fn run_create(&self, pending: PendingCreate) {
		let task = pending.task.clone();
		let outcome = task.cancellable(self.create_from_template(pending)).await;
		self.settle(&task, outcome).await;
	}

	async fn settle(&self, task: &TaskHandle, outcome: Result<Value>) {
		match outcome {
			Ok(result) => task.finish(result),
			Err(error) => {
				if let Some(id) = task.created()
					&& let Err(error) = self.instances.discard(id).await
				{
					tracing::warn!(%error, instance = id, "could not remove the server of a failed copy");
				}
				task.fail(error);
			}
		}
	}

	async fn clone_server(&self, pending: PendingClone) -> Result<Value> {
		let PendingClone { source, name, include_world, owner, task, lock } = pending;
		let blueprint = Blueprint {
			create: CreateInstance {
				name,
				slug: None,
				loader: source.loader,
				mc_version: source.mc_version.clone(),
				loader_version: source.loader_version.clone(),
				java_runtime_id: source.java_runtime_id,
				java_component: None,
				port: None,
				upnp_enabled: None,
				accept_eula: true,
				imported: source.imported,
				defer_install: true,
			},
			settings: settings_of(&source),
			content: self.content.portable_content(source.id).await?,
		};
		let (instance, filling) = self.create_server(&blueprint.create, owner, &task).await?;
		task.shield(self.while_saves_paused(&source, include_world, &task, async {
			let excludes = excludes(CopyKind::Clone, &world_folders(&source.directory).await?, include_world);
			let (from, to, copier) = (source.directory.clone(), instance.directory.clone(), task.clone());
			blocking(move || crate::copy::copy_tree(&from, &to, &excludes, &copier)).await
		}))
		.await?;
		drop(lock);
		if let Some(banner) = &source.banner_path {
			match tokio::fs::read(banner).await {
				Ok(bytes) => {
					if let Err(error) = self.instances.set_banner(instance.id, bytes).await {
						tracing::warn!(%error, instance = instance.id, "could not copy the banner to the clone");
					}
				}
				Err(error) => tracing::warn!(%error, instance = source.id, "could not read the banner to clone"),
			}
		}
		self.finish_setup(&instance, blueprint, filling, &task).await
	}

	async fn create_from_template(&self, pending: PendingCreate) -> Result<Value> {
		let PendingCreate { template, name, port, owner, task } = pending;
		let loader: Loader = template
			.loader
			.parse()
			.map_err(|_| CommonError::Invalid(format!("the template has an unknown server type {}", template.loader)))?;
		let blueprint = Blueprint {
			create: CreateInstance {
				name,
				slug: None,
				loader,
				mc_version: template.mc_version.clone(),
				loader_version: template.loader_version.clone(),
				java_runtime_id: None,
				java_component: None,
				port,
				upnp_enabled: None,
				accept_eula: true,
				imported: template.imported,
				defer_install: true,
			},
			settings: UpdateInstance {
				jvm_args: Some(template.jvm_args.clone()),
				minecraft_args: Some(template.minecraft_args.clone()),
				memory_min_mb: u32::try_from(template.memory_min).ok(),
				memory_max_mb: u32::try_from(template.memory_max).ok(),
				..UpdateInstance::default()
			},
			content: store::content(self.db.pool(), template.id).await?,
		};
		let (instance, filling) = self.create_server(&blueprint.create, owner, &task).await?;
		task.progress(0.0, "Unpacking the template");
		task.shield(self.backups.restore_template(&template.snapshot_id, instance.directory.clone(), &task)).await?;
		self.finish_setup(&instance, blueprint, filling, &task).await
	}

	async fn save(&self, pending: PendingSave) -> Result<Value> {
		let PendingSave { source, name, description, include_world, shared, owner, task, lock } = pending;
		let content = self.content.portable_content(source.id).await?;
		let id = task
			.shield(async {
				let info = self
					.while_saves_paused(&source, include_world, &task, async {
						let excludes = excludes(CopyKind::Template, &world_folders(&source.directory).await?, include_world);
						self.backups.save_template(source.directory.clone(), excludes, &task).await
					})
					.await?;
				let new = NewTemplate {
					name: &name,
					description: &description,
					shared,
					created_by: owner,
					source_name: &source.name,
					snapshot_id: &info.id,
					loader: &source.loader.to_string(),
					mc_version: &source.mc_version,
					loader_version: source.loader_version.as_deref(),
					jvm_args: &source.jvm_args,
					minecraft_args: &source.minecraft_args,
					memory_min: source.memory_min_mb,
					memory_max: source.memory_max_mb,
					imported: source.imported,
					includes_world: include_world,
					file_count: info.file_count,
					size_bytes: info.size_bytes,
				};
				match store::insert(self.db.pool(), &new, &content).await {
					Ok(id) => Ok(id),
					Err(error) => {
						if let Err(error) = self.backups.remove_template(&info.id).await {
							tracing::warn!(%error, "could not remove the files of a template that was not saved");
						}
						Err(error)
					}
				}
			})
			.await?;
		drop(lock);
		// The template is on disk already, so its record is written now instead of at the next flush.
		if let Err(error) = self.db.flush().await {
			tracing::warn!(%error, template = id, "could not save the database after saving a template");
		}
		Ok(json!({ "template_id": id }))
	}

	async fn create_server(
		&self,
		create: &CreateInstance,
		owner: UserId,
		task: &TaskHandle,
	) -> Result<(Instance, OperationLock)> {
		task.progress(0.0, "Creating the server");
		task.shield(async {
			let instance = self.instances.create(create.clone(), owner).await?;
			task.set_created(instance.id);
			let filling = self.instances.begin_operation(instance.id, Operation::Restore)?;
			Ok((instance, filling))
		})
		.await
	}

	async fn finish_setup(&self, instance: &Instance, blueprint: Blueprint, filling: OperationLock, task: &TaskHandle) -> Result<Value> {
		task.progress(1.0, "Setting up the server");
		self.instances.update(instance.id, blueprint.settings).await?;
		self.content.adopt_content(instance.id, &blueprint.content).await?;
		let notes = self.instances.adopt_copied_files(instance.id).await?;
		drop(filling);
		let needs_install = blueprint.create.loader != Loader::Custom
			&& !blueprint.create.imported
			&& !obsidian_instances::is_installed(&instance.directory);
		if needs_install {
			task.progress(0.0, "Installing server files");
			self.instances.install_and_wait(instance.id).await?;
		}
		Ok(json!({ "instance_id": instance.id, "notes": notes }))
	}

	/// Runs `work` with world saving turned off when the worlds are read from a running server, so they are copied
	/// in a consistent state.
	async fn while_saves_paused<T>(
		&self,
		source: &Instance,
		include_world: bool,
		task: &TaskHandle,
		work: impl Future<Output = Result<T>>,
	) -> Result<T> {
		let live = include_world && self.instances.is_active_instance(source.id);
		if live {
			task.progress(0.0, "Saving the world");
			self.instances.pause_saves(source.id).await?;
		}
		let outcome = work.await;
		if live && let Err(error) = self.instances.resume_saves(source.id).await {
			tracing::warn!(%error, instance = source.id, "could not turn world saving back on");
		}
		outcome
	}
}

fn settings_of(source: &Instance) -> UpdateInstance {
	UpdateInstance {
		jvm_args: Some(source.jvm_args.clone()),
		minecraft_args: Some(source.minecraft_args.clone()),
		memory_min_mb: Some(source.memory_min_mb),
		memory_max_mb: Some(source.memory_max_mb),
		rcon_enabled: Some(source.rcon_enabled),
		crash_restart: Some(source.crash_restart),
		wake_on_join: Some(source.wake_on_join),
		..UpdateInstance::default()
	}
}

async fn world_folders(dir: &std::path::Path) -> Result<BTreeSet<String>> {
	let dir: PathBuf = dir.to_path_buf();
	blocking(move || obsidian_worlds::all_world_folders(&dir)).await
}

async fn blocking<T, F>(work: F) -> Result<T>
where
	F: FnOnce() -> Result<T> + Send + 'static,
	T: Send + 'static,
{
	tokio::task::spawn_blocking(work).await.map_err(|error| CommonError::Other(error.to_string()))?
}
