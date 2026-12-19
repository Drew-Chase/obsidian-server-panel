//! Content rows that travel with a server's files when it is cloned or saved as a template, so a copy keeps the
//! platform links that updates and the Discover pages rely on.

use obsidian_common::Result;

use super::ContentManager;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PortableContent {
	pub filename: String,
	pub name: Option<String>,
	pub project_id: Option<String>,
	pub version_id: Option<String>,
	pub icon: Option<Vec<u8>>,
	pub platform: Option<i64>,
	pub kind: i64,
	pub mod_id: Option<String>,
	pub depends: String,
	pub minecraft_range: Option<String>,
	pub metadata_version: i64,
	pub match_attempted: bool,
	pub pinned: bool,
}

macro_rules! columns {
	() => {
		"filename, name, project_id, version_id, icon, platform, kind, mod_id, depends, minecraft_range, metadata_version, match_attempted, pinned"
	};
}

impl ContentManager {
	/// The content rows of a server as they stand on disk. Staged updates and kept previous builds live in the
	/// server's `.obsidian` folder, which copies leave behind, so they are not part of it.
	pub async fn portable_content(&self, instance_id: i64) -> Result<Vec<PortableContent>> {
		let _files = self.files.lock().await;
		let rows = sqlx::query_as(concat!("SELECT ", columns!(), " FROM mods WHERE instance_id = ? ORDER BY id"))
			.bind(instance_id)
			.fetch_all(self.db.pool())
			.await?;
		Ok(rows)
	}

	/// Records the content of a server whose files were just copied in, replacing any rows it has.
	pub async fn adopt_content(&self, instance_id: i64, items: &[PortableContent]) -> Result<()> {
		let _files = self.files.lock().await;
		let mut tx = self.db.pool().begin().await?;
		sqlx::query("DELETE FROM mods WHERE instance_id = ?").bind(instance_id).execute(&mut *tx).await?;
		for item in items {
			sqlx::query(concat!("INSERT INTO mods (instance_id, ", columns!(), ") VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"))
				.bind(instance_id)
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
		self.scanned.invalidate(&instance_id);
		Ok(())
	}
}
