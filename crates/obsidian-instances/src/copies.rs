//! Settles a server whose files were copied from another server or a template, so it shares no ports or RCON
//! password with the server they came from.

use obsidian_common::{InstanceId, Result};

use crate::icon::ICON_FILE;
use crate::manager::InstanceManager;
use crate::properties;
use crate::rcon_config::PASSWORD_KEY;

impl InstanceManager {
	/// Gives the copy its own RCON password and ports, and records its icon. Returns the web map port clashes that
	/// could not be moved, because their config cannot be edited here.
	pub async fn adopt_copied_files(&self, id: InstanceId) -> Result<Vec<String>> {
		let instance = self.get(id).await?;
		let mut stored = properties::read(&instance.directory).await?;
		if !stored.is_empty() {
			if stored.remove(PASSWORD_KEY).is_some() {
				properties::write(&instance.directory, &stored).await?;
			}
			self.write_managed_properties(&instance).await?;
		}
		if tokio::fs::try_exists(instance.directory.join(ICON_FILE)).await? {
			sqlx::query("UPDATE instances SET icon_path = ? WHERE id = ?")
				.bind(instance.directory.join(ICON_FILE).to_string_lossy())
				.bind(id)
				.execute(self.db.pool())
				.await?;
		}
		self.move_clashing_map_ports(id).await
	}
}
