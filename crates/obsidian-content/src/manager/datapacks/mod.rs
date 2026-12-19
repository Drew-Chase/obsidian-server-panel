mod level;
mod pack;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::PathBuf;

use obsidian_common::{CommonError, Result, UserId};
use serde::Serialize;
use tracing::warn;
use utoipa::ToSchema;

use super::store::{self, DISABLED_SUFFIX};
use super::{ContentManager, ContentSource, NewRecord, content_filename, safe_filename};
use crate::model::InstalledContent;
use crate::platform::{Kind, Platform};
use level::{LEVEL_DAT, PackLists};
use pack::DiskPack;

use pack::require_pack;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WorldInfo {
	pub name: String,
	/// The world the server loads, from `level-name`.
	pub current: bool,
	/// False until the server has created `level.dat`; the load order cannot be saved before that.
	pub generated: bool,
	pub packs: usize,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DataPack {
	pub filename: String,
	pub name: String,
	pub description: Option<String>,
	pub pack_format: Option<i64>,
	pub folder: bool,
	pub size: i64,
	pub enabled: bool,
	/// Installed content id, present for packs in the loaded world, which updates can follow.
	pub content_id: Option<i64>,
	pub source: Option<ContentSource>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DataPackList {
	pub world: String,
	pub current: bool,
	/// Whether the load order can be saved: `level.dat` exists.
	pub ordered: bool,
	/// The world is loaded by a running server, which would overwrite changes to the load order.
	pub locked: bool,
	/// Enabled packs first, highest priority at the top, then disabled packs.
	pub packs: Vec<DataPack>,
}

struct Resolved {
	dir: PathBuf,
	current: bool,
}

async fn blocking<T: Send + 'static>(task: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
	tokio::task::spawn_blocking(task)
		.await
		.map_err(|error| CommonError::Other(error.to_string()))?
}

pub(crate) async fn checked_pack(bytes: Vec<u8>) -> Result<Vec<u8>> {
	blocking(move || require_pack(&bytes).map(|()| bytes)).await
}

impl ContentManager {
	pub async fn worlds(&self, instance_id: i64) -> Result<Vec<WorldInfo>> {
		let root = self.paths.instance_dir(instance_id);
		let current = self.level_name(instance_id).await?;
		blocking(move || list_worlds(&root, &current)).await
	}

	pub async fn datapacks(&self, active: bool, instance_id: i64, world: &str) -> Result<DataPackList> {
		let resolved = self.resolve_world(instance_id, world).await?;
		let locked = resolved.current && active;
		let tracked = if resolved.current { self.tracked_datapacks(instance_id).await? } else { HashMap::new() };
		let folder = resolved.dir.join("datapacks");
		let dir = resolved.dir.clone();
		let (disk, lists) = blocking(move || Ok((pack::scan(&folder)?, level::read(&dir).ok().flatten()))).await?;
		Ok(DataPackList {
			world: world.to_owned(),
			current: resolved.current,
			ordered: lists.is_some(),
			locked,
			packs: arrange(disk, lists.as_ref(), &tracked),
		})
	}

	pub async fn set_datapack_order(&self, active: bool, instance_id: i64, world: &str, top_down: &[String]) -> Result<()> {
		let resolved = self.resolve_world(instance_id, world).await?;
		ensure_unlocked(active, &resolved)?;
		if !self.has_order(&resolved.dir).await {
			return Err(CommonError::Conflict(
				"this world has no saved load order yet (level.dat is missing or unreadable); start the server once so it can create one".into(),
			));
		}
		let _files = self.files.lock().await;
		let folder = resolved.dir.join("datapacks");
		let dir = resolved.dir.clone();
		let top_down = top_down.to_vec();
		blocking(move || {
			let lists = level::read(&dir)?.unwrap_or_default();
			let mut enabled: Vec<String> = pack::scan(&folder)?
				.into_iter()
				.filter(|disk| !disk.renamed_off && !lists.is_disabled(&PackLists::pack_id(&disk.filename)))
				.map(|disk| disk.filename)
				.collect();
			let mut requested = top_down.clone();
			enabled.sort();
			requested.sort();
			if enabled != requested {
				return Err(CommonError::Invalid("the order must list every enabled data pack exactly once".into()));
			}
			let ids: Vec<String> = top_down.iter().rev().map(|name| PackLists::pack_id(name)).collect();
			level::update(&dir, |lists| lists.arrange(&ids))
		})
		.await
	}

	pub async fn set_datapack_enabled(
		&self,
		active: bool,
		instance_id: i64,
		world: &str,
		filename: &str,
		enabled: bool,
	) -> Result<()> {
		let resolved = self.resolve_world(instance_id, world).await?;
		ensure_unlocked(active, &resolved)?;
		let _files = self.files.lock().await;
		let disk = self.find_datapack(&resolved, filename).await?;
		let stem = disk.stem().to_owned();
		let ordered = self.has_order(&resolved.dir).await;
		let rename_to = match (ordered, enabled, disk.renamed_off) {
			(_, true, true) => Some(stem.clone()),
			(false, false, false) => Some(format!("{stem}{DISABLED_SUFFIX}")),
			_ => None,
		};
		let folder = resolved.dir.join("datapacks");
		if let Some(target) = &rename_to {
			if tokio::fs::try_exists(folder.join(target)).await? {
				return Err(CommonError::Conflict(format!("'{target}' already exists")));
			}
			tokio::fs::rename(folder.join(filename), folder.join(target)).await?;
			if resolved.current && let Some(row) = store::by_filename(self.db.pool(), instance_id, filename).await? {
				store::rename(self.db.pool(), row.id, target).await?;
			}
		}
		if ordered {
			let dir = resolved.dir.clone();
			let id = PackLists::pack_id(&stem);
			blocking(move || level::update(&dir, |lists| if enabled { lists.enable(&id) } else { lists.disable(&id) })).await?;
		}
		Ok(())
	}

	pub async fn remove_datapack(&self, active: bool, instance_id: i64, world: &str, filename: &str) -> Result<()> {
		let resolved = self.resolve_world(instance_id, world).await?;
		let locked = resolved.current && active;
		let _files = self.files.lock().await;
		let disk = self.find_datapack(&resolved, filename).await?;
		let path = resolved.dir.join("datapacks").join(filename);
		if disk.folder {
			tokio::fs::remove_dir_all(&path).await?;
		} else {
			tokio::fs::remove_file(&path).await?;
		}
		if resolved.current && let Some(row) = store::by_filename(self.db.pool(), instance_id, filename).await? {
			store::delete(self.db.pool(), row.id).await?;
		}
		if !locked && self.has_order(&resolved.dir).await {
			let dir = resolved.dir.clone();
			let id = PackLists::pack_id(disk.stem());
			if let Err(error) = blocking(move || level::update(&dir, |lists| lists.forget(&id))).await {
				warn!(%error, world, filename, "could not drop a removed data pack from level.dat");
			}
		}
		Ok(())
	}

	pub async fn upload_datapack(&self, instance_id: i64, world: &str, filename: &str, bytes: Vec<u8>) -> Result<()> {
		let resolved = self.resolve_world(instance_id, world).await?;
		let name = content_filename(Kind::DataPack, filename)?.to_owned();
		let bytes = checked_pack(bytes).await?;
		self.add_datapack_file(instance_id, &resolved, &name, &bytes).await?;
		if resolved.current {
			self.spawn_auto_link(instance_id);
		}
		Ok(())
	}

	pub async fn install_datapack(
		&self,
		instance_id: i64,
		world: &str,
		platform: Platform,
		project_id: &str,
		version_id: &str,
		owner: Option<UserId>,
	) -> Result<()> {
		let resolved = self.resolve_world(instance_id, world).await?;
		if resolved.current {
			self.install(instance_id, platform, project_id, version_id, Kind::DataPack, owner).await?;
			return Ok(());
		}
		let provider = self.provider(platform)?.clone();
		let task = self.tasks.create("content.datapack", format!("Installing {project_id}"), owner);
		let outcome = async {
			let (version, bytes) = self.download_verified(provider.as_ref(), project_id, version_id, &task).await?;
			let bytes = checked_pack(bytes).await?;
			let name = content_filename(Kind::DataPack, &version.file_name)?.to_owned();
			self.add_datapack_file(instance_id, &resolved, &name, &bytes).await
		}
		.await;
		match &outcome {
			Ok(()) => task.finish(serde_json::json!({ "world": world })),
			Err(error) => task.fail(error),
		}
		outcome
	}

	async fn add_datapack_file(
		&self,
		instance_id: i64,
		resolved: &Resolved,
		filename: &str,
		bytes: &[u8],
	) -> Result<()> {
		if resolved.current {
			let record = NewRecord {
				instance_id,
				filename,
				project_id: None,
				version_id: None,
				platform: None,
				kind: Kind::DataPack,
				icon: None,
			};
			self.add_file(&record, bytes).await?;
			return Ok(());
		}
		let _files = self.files.lock().await;
		super::install::write_new(&resolved.dir.join("datapacks").join(filename), bytes).await
	}

	async fn tracked_datapacks(&self, instance_id: i64) -> Result<HashMap<String, InstalledContent>> {
		self.refresh(instance_id).await?;
		Ok(store::list(self.db.pool(), instance_id)
			.await?
			.into_iter()
			.filter(|item| item.kind == Kind::DataPack)
			.map(|item| (item.filename.clone(), item))
			.collect())
	}

	async fn find_datapack(&self, resolved: &Resolved, filename: &str) -> Result<DiskPack> {
		if safe_filename(filename)? != filename {
			return Err(CommonError::Invalid(format!("invalid file name '{filename}'")));
		}
		let folder = resolved.dir.join("datapacks");
		blocking(move || pack::scan(&folder))
			.await?
			.into_iter()
			.find(|disk| disk.filename == filename)
			.ok_or_else(|| CommonError::NotFound(format!("data pack '{filename}'")))
	}

	async fn resolve_world(&self, instance_id: i64, world: &str) -> Result<Resolved> {
		super::store::java_instance(self.db.pool(), instance_id).await?;
		if safe_filename(world).map_err(|_| CommonError::Invalid(format!("invalid world name '{world}'")))? != world {
			return Err(CommonError::Invalid(format!("invalid world name '{world}'")));
		}
		let current = self.level_name(instance_id).await? == world;
		let dir = self.paths.instance_dir(instance_id).join(world);
		if !current && !tokio::fs::metadata(&dir).await.is_ok_and(|meta| meta.is_dir()) {
			return Err(CommonError::NotFound(format!("world '{world}'")));
		}
		Ok(Resolved { dir, current })
	}

	async fn has_order(&self, dir: &std::path::Path) -> bool {
		let dir = dir.to_owned();
		blocking(move || Ok(level::read(&dir).ok().flatten().is_some())).await.unwrap_or(false)
	}
}

fn list_worlds(root: &std::path::Path, current: &str) -> Result<Vec<WorldInfo>> {
	let mut worlds = Vec::new();
	let mut names = Vec::new();
	for entry in std::fs::read_dir(root)? {
		let entry = entry?;
		let Ok(name) = entry.file_name().into_string() else { continue };
		if !name.starts_with('.') && entry.file_type()?.is_dir() {
			names.push(name);
		}
	}
	for name in &names {
		let dir = root.join(name);
		let generated = dir.join(LEVEL_DAT).is_file();
		let is_current = name == current;
		if !generated && !is_current {
			continue;
		}
		let dimension_of_sibling = ["_nether", "_the_end"]
			.iter()
			.any(|suffix| name.strip_suffix(suffix).is_some_and(|base| names.iter().any(|other| other == base)));
		if dimension_of_sibling && !is_current {
			continue;
		}
		worlds.push(WorldInfo {
			name: name.clone(),
			current: is_current,
			generated,
			packs: pack::scan(&dir.join("datapacks"))?.len(),
		});
	}
	if !worlds.iter().any(|world| world.current) {
		worlds.push(WorldInfo { name: current.to_owned(), current: true, generated: false, packs: 0 });
	}
	worlds.sort_by(|a, b| b.current.cmp(&a.current).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
	Ok(worlds)
}

fn arrange(disk: Vec<DiskPack>, lists: Option<&PackLists>, tracked: &HashMap<String, InstalledContent>) -> Vec<DataPack> {
	let mut packs: Vec<(Option<i64>, DataPack)> = disk
		.into_iter()
		.map(|disk| {
			let id = PackLists::pack_id(disk.stem());
			let enabled = !disk.renamed_off && !lists.is_some_and(|lists| lists.is_disabled(&id));
			let rank = lists
				.and_then(|lists| lists.enabled.iter().position(|entry| *entry == id))
				.map_or(i64::MAX, |position| position as i64);
			let row = tracked.get(&disk.filename);
			let name = disk.stem();
			let name = name.strip_suffix(".zip").or_else(|| name.strip_suffix(".ZIP")).unwrap_or(name).to_owned();
			let pack = DataPack {
				name,
				description: disk.description.clone(),
				pack_format: disk.pack_format,
				folder: disk.folder,
				size: disk.size as i64,
				enabled,
				content_id: row.map(|row| row.id),
				source: row.and_then(source_of),
				filename: disk.filename,
			};
			(enabled.then_some(rank), pack)
		})
		.collect();
	packs.sort_by(|(a, _), (b, _)| match (a, b) {
		(Some(a), Some(b)) => b.cmp(a),
		(Some(_), None) => std::cmp::Ordering::Less,
		(None, Some(_)) => std::cmp::Ordering::Greater,
		(None, None) => std::cmp::Ordering::Equal,
	});
	packs.into_iter().map(|(_, pack)| pack).collect()
}

fn source_of(item: &InstalledContent) -> Option<ContentSource> {
	Some(ContentSource {
		platform: item.platform?,
		project_id: item.project_id.clone()?,
		version_id: item.version_id.clone()?,
	})
}

fn ensure_unlocked(active: bool, resolved: &Resolved) -> Result<()> {
	if resolved.current && active {
		return Err(CommonError::Conflict(
			"stop the server first: it rewrites the data pack order when it saves the world".into(),
		));
	}
	Ok(())
}
