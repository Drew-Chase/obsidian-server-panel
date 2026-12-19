use chrono::DateTime;
use obsidian_common::{CommonError, Result, UserId};
use obsidian_content::PortableContent;
use sqlx::{FromRow, SqlitePool};

use crate::model::Template;

macro_rules! template_select {
	($tail:literal) => {
		concat!(
			"SELECT t.id, t.name, t.description, t.shared, t.created_by, u.username AS creator_name, t.source_name, t.snapshot_id, ",
			"t.loader, t.mc_version, t.loader_version, t.jvm_args, t.minecraft_args, t.memory_min, t.memory_max, t.imported, ",
			"t.includes_world, t.file_count, t.size_bytes, t.created_at, ",
			"(SELECT COUNT(*) FROM server_template_content c WHERE c.template_id = t.id) AS content_count ",
			"FROM server_templates t LEFT JOIN users u ON u.id = t.created_by ",
			$tail
		)
	};
}

macro_rules! content_columns {
	() => {
		"filename, name, project_id, version_id, icon, platform, kind, mod_id, depends, minecraft_range, metadata_version, match_attempted, pinned"
	};
}

#[derive(Debug, Clone, FromRow)]
pub(crate) struct TemplateRow {
	pub id: i64,
	pub name: String,
	pub description: String,
	pub shared: bool,
	pub created_by: Option<UserId>,
	pub creator_name: Option<String>,
	pub source_name: String,
	pub snapshot_id: String,
	pub loader: String,
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub jvm_args: String,
	pub minecraft_args: String,
	pub memory_min: i64,
	pub memory_max: i64,
	pub imported: bool,
	pub includes_world: bool,
	pub file_count: i64,
	pub size_bytes: i64,
	pub created_at: i64,
	pub content_count: i64,
}

impl TemplateRow {
	pub fn is_visible_to(&self, user: UserId, is_admin: bool) -> bool {
		is_admin || self.shared || self.created_by == Some(user)
	}

	pub fn can_manage(&self, user: UserId, is_admin: bool) -> bool {
		is_admin || self.created_by == Some(user)
	}

	pub fn view(&self, user: UserId, is_admin: bool, available: bool) -> Template {
		Template {
			id: self.id,
			name: self.name.clone(),
			description: self.description.clone(),
			shared: self.shared,
			created_by: self.created_by,
			creator_name: self.creator_name.clone(),
			source_name: self.source_name.clone(),
			loader: self.loader.clone(),
			mc_version: self.mc_version.clone(),
			loader_version: self.loader_version.clone(),
			memory_min_mb: u32::try_from(self.memory_min).unwrap_or(0),
			memory_max_mb: u32::try_from(self.memory_max).unwrap_or(0),
			includes_world: self.includes_world,
			file_count: u64::try_from(self.file_count).unwrap_or(0),
			size_bytes: u64::try_from(self.size_bytes).unwrap_or(0),
			content_count: u64::try_from(self.content_count).unwrap_or(0),
			created_at: DateTime::from_timestamp(self.created_at, 0).unwrap_or_default(),
			can_manage: self.can_manage(user, is_admin),
			available,
		}
	}
}

pub(crate) struct NewTemplate<'a> {
	pub name: &'a str,
	pub description: &'a str,
	pub shared: bool,
	pub created_by: UserId,
	pub source_name: &'a str,
	pub snapshot_id: &'a str,
	pub loader: &'a str,
	pub mc_version: &'a str,
	pub loader_version: Option<&'a str>,
	pub jvm_args: &'a str,
	pub minecraft_args: &'a str,
	pub memory_min: u32,
	pub memory_max: u32,
	pub imported: bool,
	pub includes_world: bool,
	pub file_count: u64,
	pub size_bytes: u64,
}

pub(crate) async fn list(pool: &SqlitePool) -> Result<Vec<TemplateRow>> {
	Ok(sqlx::query_as(template_select!("ORDER BY t.name COLLATE NOCASE, t.id")).fetch_all(pool).await?)
}

pub(crate) async fn get(pool: &SqlitePool, id: i64) -> Result<TemplateRow> {
	sqlx::query_as(template_select!("WHERE t.id = ?"))
		.bind(id)
		.fetch_optional(pool)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("template {id}")))
}

pub(crate) async fn insert(pool: &SqlitePool, new: &NewTemplate<'_>, content: &[PortableContent]) -> Result<i64> {
	let mut tx = pool.begin().await?;
	let id: i64 = sqlx::query_scalar(
		"INSERT INTO server_templates (name, description, shared, created_by, source_name, snapshot_id, loader, mc_version, \
		 loader_version, jvm_args, minecraft_args, memory_min, memory_max, imported, includes_world, file_count, size_bytes) \
		 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
	)
	.bind(new.name)
	.bind(new.description)
	.bind(new.shared)
	.bind(new.created_by)
	.bind(new.source_name)
	.bind(new.snapshot_id)
	.bind(new.loader)
	.bind(new.mc_version)
	.bind(new.loader_version)
	.bind(new.jvm_args)
	.bind(new.minecraft_args)
	.bind(i64::from(new.memory_min))
	.bind(i64::from(new.memory_max))
	.bind(new.imported)
	.bind(new.includes_world)
	.bind(i64::try_from(new.file_count).unwrap_or(i64::MAX))
	.bind(i64::try_from(new.size_bytes).unwrap_or(i64::MAX))
	.fetch_one(&mut *tx)
	.await?;
	for item in content {
		sqlx::query(concat!(
			"INSERT OR IGNORE INTO server_template_content (template_id, ",
			content_columns!(),
			") VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"
		))
		.bind(id)
		.bind(&item.filename)
		.bind(&item.name)
		.bind(&item.project_id)
		.bind(&item.version_id)
		.bind(&item.icon)
		.bind(item.platform)
		.bind(item.kind)
		.bind(&item.mod_id)
		.bind(&item.depends)
		.bind(&item.minecraft_range)
		.bind(item.metadata_version)
		.bind(item.match_attempted)
		.bind(item.pinned)
		.execute(&mut *tx)
		.await?;
	}
	tx.commit().await?;
	Ok(id)
}

pub(crate) async fn content(pool: &SqlitePool, id: i64) -> Result<Vec<PortableContent>> {
	Ok(sqlx::query_as(concat!("SELECT ", content_columns!(), " FROM server_template_content WHERE template_id = ? ORDER BY filename"))
		.bind(id)
		.fetch_all(pool)
		.await?)
}

pub(crate) async fn update(pool: &SqlitePool, id: i64, name: &str, description: &str, shared: bool) -> Result<()> {
	sqlx::query("UPDATE server_templates SET name = ?, description = ?, shared = ? WHERE id = ?")
		.bind(name)
		.bind(description)
		.bind(shared)
		.bind(id)
		.execute(pool)
		.await?;
	Ok(())
}

pub(crate) async fn delete(pool: &SqlitePool, id: i64) -> Result<()> {
	sqlx::query("DELETE FROM server_templates WHERE id = ?").bind(id).execute(pool).await?;
	Ok(())
}
