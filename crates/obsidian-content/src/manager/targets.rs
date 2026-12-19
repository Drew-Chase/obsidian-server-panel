use std::io::{Read, Seek};
use std::path::Path;

use obsidian_common::{CommonError, Result, TaskHandle, UserId};
use obsidian_instances::{InstanceManager, read_server_properties, write_server_properties};
use serde::Serialize;
use utoipa::ToSchema;

use super::sources::{self, ContentSource, WORLD};
use super::{ContentManager, LEVEL_NAME_KEY, level_name, safe_filename};
use crate::archive;
use crate::platform::Platform;

const LEVEL_DAT: &str = "level.dat";

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstalledWorld {
	pub level_name: String,
	pub source: Option<ContentSource>,
}

impl ContentManager {
	pub async fn install_world(
		&self,
		instances: &InstanceManager,
		instance_id: i64,
		platform: Platform,
		project_id: &str,
		version_id: &str,
		owner: Option<UserId>,
	) -> Result<InstalledWorld> {
		let task = self
			.tasks
			.create("content.world", format!("Installing world {project_id}"), owner);
		let outcome = self
			.run_world_install(instances, instance_id, platform, project_id, version_id, &task)
			.await;
		match &outcome {
			Ok(world) => task.finish(serde_json::to_value(world).unwrap_or_default()),
			Err(error) => task.fail(error),
		}
		outcome
	}

	async fn run_world_install(
		&self,
		instances: &InstanceManager,
		instance_id: i64,
		platform: Platform,
		project_id: &str,
		version_id: &str,
		task: &TaskHandle,
	) -> Result<InstalledWorld> {
		super::store::java_instance(self.db.pool(), instance_id).await?;
		if instances.is_active_instance(instance_id) {
			return Err(CommonError::Conflict("stop the server before switching worlds".into()));
		}
		let provider = self.provider(platform)?.clone();
		let staged = self.staged_download();
		let version = self
			.download_verified_to(provider.as_ref(), project_id, version_id, staged.path(), task)
			.await?;
		task.progress(0.85, "Extracting world");
		let dir = self.paths.instance_dir(instance_id);
		let level = unused_level_name(&dir, &version.file_name).await?;
		let (source, extract_to) = (staged.path().to_owned(), dir.join(&level));
		archive::on_task(task, 0.85, 0.98, move |progress| {
			let root = world_root(archive::file_reader(&source)?)?;
			archive::extract_prefixes(archive::file_reader(&source)?, &[root], &extract_to, Some(progress))
		})
		.await?;
		let mut properties = read_server_properties(&dir).await?;
		properties.insert(LEVEL_NAME_KEY.to_owned(), level.clone());
		write_server_properties(&dir, &properties).await?;
		let source = ContentSource {
			platform,
			project_id: project_id.to_owned(),
			version_id: version_id.to_owned(),
		};
		sources::set(self.db.pool(), instance_id, WORLD, &source, &level).await?;
		Ok(InstalledWorld {
			level_name: level,
			source: Some(source),
		})
	}

	pub async fn level_name(&self, instance_id: i64) -> Result<String> {
		Ok(level_name(&read_server_properties(&self.paths.instance_dir(instance_id)).await?))
	}

	pub async fn world_source(&self, instance_id: i64, level_name: &str) -> Result<Option<ContentSource>> {
		Ok(sources::get(self.db.pool(), instance_id, WORLD)
			.await?
			.filter(|(_, target)| target == level_name)
			.map(|(source, _)| source))
	}

	/// Forgets where a world came from once its folder was deleted or replaced, so a new world of that name is not credited
	/// to the old download.
	pub async fn forget_world_source(&self, instance_id: i64, level_name: &str) -> Result<()> {
		if self.world_source(instance_id, level_name).await?.is_some() {
			sources::clear(self.db.pool(), instance_id, WORLD).await?;
		}
		Ok(())
	}
}

pub(crate) fn world_root(source: impl Read + Seek) -> Result<String> {
	let archive = archive::open_reader(source)?;
	archive
		.file_names()
		.filter_map(Result::ok)
		.filter(|name| name.rsplit('/').next() == Some(LEVEL_DAT))
		.map(|name| name[..name.len() - LEVEL_DAT.len()].to_owned())
		.min_by_key(String::len)
		.ok_or_else(|| CommonError::Invalid("the download does not contain a Minecraft world (no level.dat)".into()))
}

async fn unused_level_name(dir: &Path, file_name: &str) -> Result<String> {
	let base = safe_filename(file_name)?;
	let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem);
	let slug: String = stem
		.chars()
		.map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' })
		.collect();
	let slug = if slug.is_empty() { "world".to_owned() } else { slug };
	let mut candidate = slug.clone();
	let mut suffix = 2;
	while tokio::fs::try_exists(dir.join(&candidate)).await? {
		candidate = format!("{slug}-{suffix}");
		suffix += 1;
	}
	Ok(candidate)
}
