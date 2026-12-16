//! Pauses world saves while a backup reads the files. A marker on disk records the pause, so a panel that stops halfway
//! turns saving back on when it reattaches.

use std::path::PathBuf;
use std::time::Duration;

use obsidian_common::{InstanceId, Result};
use tokio::sync::broadcast;

use crate::live::ConsoleLine;
use crate::manager::InstanceManager;

const SAVE_TIMEOUT: Duration = Duration::from_secs(30);
const SAVED_MARKERS: [&str; 2] = ["Saved the game", "Saved the world"];

impl InstanceManager {
	pub async fn pause_saves(&self, id: InstanceId) -> Result<()> {
		let mut console = self.console_lines();
		tokio::fs::write(self.paused_saves_marker(id), b"").await?;
		self.send_command(id, "save-off").await?;
		self.send_command(id, "save-all flush").await?;
		if tokio::time::timeout(SAVE_TIMEOUT, wait_for_save(&mut console, id)).await.is_err() {
			tracing::warn!(instance = id, "world save was not confirmed, backing up anyway");
		}
		Ok(())
	}

	pub async fn resume_saves(&self, id: InstanceId) -> Result<()> {
		if self.is_active_instance(id) {
			self.send_command(id, "save-on").await?;
		}
		self.clear_paused_saves(id).await;
		Ok(())
	}

	pub(crate) async fn resume_interrupted_saves(&self, id: InstanceId) {
		if !tokio::fs::try_exists(self.paused_saves_marker(id)).await.unwrap_or(false) {
			return;
		}
		match self.resume_saves(id).await {
			Ok(()) => tracing::info!(instance = id, "turned world saving back on after an interrupted backup"),
			Err(error) => tracing::error!(%error, instance = id, "could not turn world saving back on"),
		}
	}

	pub(crate) async fn clear_paused_saves(&self, id: InstanceId) {
		let _ = tokio::fs::remove_file(self.paused_saves_marker(id)).await;
	}

	fn paused_saves_marker(&self, id: InstanceId) -> PathBuf {
		self.paths.runners_dir.join(format!("{id}.saves-paused"))
	}
}

async fn wait_for_save(console: &mut broadcast::Receiver<ConsoleLine>, id: InstanceId) {
	loop {
		match console.recv().await {
			Ok(line) if line.instance == id && SAVED_MARKERS.iter().any(|marker| line.text.contains(marker)) => return,
			Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
			Err(broadcast::error::RecvError::Closed) => return,
		}
	}
}
