use std::collections::HashSet;
use std::sync::Arc;

use obsidian_backups::BackupStore;
use obsidian_common::{CommonError, InstanceId, Result, TaskHandle, TaskRegistry, UserId};
use obsidian_content::ContentManager;
use obsidian_db::Db;
use obsidian_instances::{Instance, InstanceManager, Operation, OperationLock};

use crate::model::{
	CloneRequest, CreateFromTemplateRequest, SaveTemplateRequest, Template, TemplateList, UpdateTemplateRequest, clean_description,
	clean_name, require_eula,
};
use crate::store::{self, TemplateRow};

/// Clones servers and keeps server templates. Template files live in the backup store; the database indexes them.
pub struct TemplateManager {
	pub(crate) db: Db,
	pub(crate) instances: Arc<InstanceManager>,
	pub(crate) content: Arc<ContentManager>,
	pub(crate) backups: Arc<BackupStore>,
	tasks: TaskRegistry,
}

/// A clone that passed its checks. It holds the source server until its files are copied.
pub struct PendingClone {
	pub(crate) source: Instance,
	pub(crate) name: String,
	pub(crate) include_world: bool,
	pub(crate) owner: UserId,
	pub(crate) task: TaskHandle,
	pub(crate) lock: OperationLock,
}

/// A template save that passed its checks. It holds the source server until its files are stored.
pub struct PendingSave {
	pub(crate) source: Instance,
	pub(crate) name: String,
	pub(crate) description: String,
	pub(crate) include_world: bool,
	pub(crate) shared: bool,
	pub(crate) owner: UserId,
	pub(crate) task: TaskHandle,
	pub(crate) lock: OperationLock,
}

/// A new server from a template that passed its checks.
pub struct PendingCreate {
	pub(crate) template: TemplateRow,
	pub(crate) name: String,
	pub(crate) port: Option<u16>,
	pub(crate) owner: UserId,
	pub(crate) task: TaskHandle,
}

macro_rules! task_id {
	($($pending:ty),*) => {
		$(impl $pending {
			pub fn task_id(&self) -> u64 {
				self.task.id()
			}
		})*
	};
}
task_id!(PendingClone, PendingSave, PendingCreate);

impl PendingClone {
	pub fn name(&self) -> &str {
		&self.name
	}
}

impl PendingSave {
	pub fn name(&self) -> &str {
		&self.name
	}
}

impl PendingCreate {
	pub fn template_name(&self) -> &str {
		&self.template.name
	}
}

impl TemplateManager {
	pub fn new(
		db: Db,
		instances: Arc<InstanceManager>,
		content: Arc<ContentManager>,
		backups: Arc<BackupStore>,
		tasks: TaskRegistry,
	) -> Self {
		Self { db, instances, content, backups, tasks }
	}

	pub async fn begin_clone(&self, source: InstanceId, request: CloneRequest, owner: UserId) -> Result<PendingClone> {
		let name = clean_name(&request.name)?;
		require_eula(request.accept_eula)?;
		self.instances.ensure_quota(owner).await?;
		let source = self.instances.get(source).await?;
		let lock = self.instances.begin_operation(source.id, Operation::Copy)?;
		let task = self.tasks.create("instance.clone", format!("Clone {} as {name}", source.name), Some(owner));
		Ok(PendingClone { source, name, include_world: request.include_world, owner, task, lock })
	}

	pub async fn begin_save(&self, source: InstanceId, request: SaveTemplateRequest, owner: UserId) -> Result<PendingSave> {
		let name = clean_name(&request.name)?;
		let description = clean_description(&request.description)?;
		let source = self.instances.get(source).await?;
		let lock = self.instances.begin_operation(source.id, Operation::Copy)?;
		let task = self.tasks.create("template.save", format!("Save {} as template {name}", source.name), Some(owner));
		Ok(PendingSave {
			source,
			name,
			description,
			include_world: request.include_world,
			shared: request.shared,
			owner,
			task,
			lock,
		})
	}

	pub async fn begin_create(
		&self,
		id: i64,
		request: CreateFromTemplateRequest,
		owner: UserId,
		is_admin: bool,
	) -> Result<PendingCreate> {
		let template = self.visible(id, owner, is_admin).await?;
		let name = clean_name(&request.name)?;
		require_eula(request.accept_eula)?;
		self.instances.ensure_quota(owner).await?;
		if !self.on_disk().await?.contains(&template.snapshot_id) {
			return Err(CommonError::Conflict("this template's files are missing from the backup folder".into()));
		}
		let task = self.tasks.create("template.create", format!("Create {name} from template {}", template.name), Some(owner));
		Ok(PendingCreate { template, name, port: request.port, owner, task })
	}

	pub async fn list(&self, user: UserId, is_admin: bool) -> Result<TemplateList> {
		let on_disk = self.on_disk().await?;
		let templates = store::list(self.db.pool())
			.await?
			.into_iter()
			.filter(|row| row.is_visible_to(user, is_admin))
			.map(|row| row.view(user, is_admin, on_disk.contains(&row.snapshot_id)))
			.collect();
		let stored_bytes = if is_admin { Some(self.backups.templates_size().await?) } else { None };
		Ok(TemplateList { templates, stored_bytes })
	}

	pub async fn update(&self, id: i64, patch: UpdateTemplateRequest, user: UserId, is_admin: bool) -> Result<Template> {
		let row = self.managed(id, user, is_admin).await?;
		let name = match &patch.name {
			Some(name) => clean_name(name)?,
			None => row.name.clone(),
		};
		let description = match &patch.description {
			Some(description) => clean_description(description)?,
			None => row.description.clone(),
		};
		store::update(self.db.pool(), id, &name, &description, patch.shared.unwrap_or(row.shared)).await?;
		let updated = store::get(self.db.pool(), id).await?;
		let available = self.on_disk().await?.contains(&updated.snapshot_id);
		Ok(updated.view(user, is_admin, available))
	}

	/// Deletes a template. Servers made from it keep their files.
	pub async fn delete(&self, id: i64, user: UserId, is_admin: bool) -> Result<String> {
		let row = self.managed(id, user, is_admin).await?;
		store::delete(self.db.pool(), id).await?;
		if let Err(error) = self.backups.remove_template(&row.snapshot_id).await {
			tracing::warn!(%error, template = id, "the template was deleted but its files could not be removed");
		}
		Ok(row.name)
	}

	async fn visible(&self, id: i64, user: UserId, is_admin: bool) -> Result<TemplateRow> {
		match store::get(self.db.pool(), id).await? {
			row if row.is_visible_to(user, is_admin) => Ok(row),
			_ => Err(CommonError::NotFound(format!("template {id}"))),
		}
	}

	async fn managed(&self, id: i64, user: UserId, is_admin: bool) -> Result<TemplateRow> {
		let row = self.visible(id, user, is_admin).await?;
		if !row.can_manage(user, is_admin) {
			return Err(CommonError::Forbidden("only the template's creator or an administrator can change it".into()));
		}
		Ok(row)
	}

	async fn on_disk(&self) -> Result<HashSet<String>> {
		Ok(self.backups.template_ids().await?.into_iter().collect())
	}
}
