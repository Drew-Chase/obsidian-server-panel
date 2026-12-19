//! Pauses world saves while a backup reads the files. A marker on disk records the pause, so a panel that stops halfway
//! turns saving back on when it reattaches.

mod reply;

use std::path::PathBuf;
use std::time::Duration;

use obsidian_common::{InstanceId, Result};
use tokio::sync::broadcast;

use crate::live::ConsoleLine;
use crate::manager::InstanceManager;
use reply::{SaveReply, save_reply};

const SAVE_TIMEOUT: Duration = Duration::from_secs(30);

impl InstanceManager {
	pub async fn pause_saves(&self, id: InstanceId) -> Result<()> {
		let loader = self.get(id).await?.loader;
		if loader.is_proxy() {
			return Ok(());
		}
		tokio::fs::write(self.paused_saves_marker(id), b"").await?;
		if loader.is_bedrock() {
			if !self.hold_bedrock_saves(id, SAVE_TIMEOUT).await? {
				tracing::warn!(instance = id, "the Bedrock server did not confirm its files are ready, backing up anyway");
			}
			return Ok(());
		}
		let mut console = self.console_lines();
		self.send_command(id, "save-off").await?;
		self.send_command(id, "save-all flush").await?;
		match tokio::time::timeout(SAVE_TIMEOUT, wait_for_save(&mut console, id)).await {
			Ok(Some(SaveReply::Saved)) => {}
			Ok(Some(SaveReply::Failed)) => {
				tracing::warn!(instance = id, "the server could not save the world, backing up anyway");
			}
			Ok(Some(SaveReply::Unsupported)) => {
				tracing::info!(instance = id, "the server has no save command, backing up without a save");
			}
			Ok(None) | Err(_) => tracing::warn!(instance = id, "world save was not confirmed, backing up anyway"),
		}
		Ok(())
	}

	pub async fn resume_saves(&self, id: InstanceId) -> Result<()> {
		if self.is_active_instance(id) {
			let loader = self.get(id).await?.loader;
			if !loader.is_proxy() {
				let command = if loader.is_bedrock() { crate::bedrock::RESUME_SAVES } else { "save-on" };
				self.send_command(id, command).await?;
			}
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

async fn wait_for_save(console: &mut broadcast::Receiver<ConsoleLine>, id: InstanceId) -> Option<SaveReply> {
	loop {
		match console.recv().await {
			Ok(line) if line.instance == id => {
				if let Some(reply) = save_reply(&line.text) {
					return Some(reply);
				}
			}
			Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
			Err(broadcast::error::RecvError::Closed) => return None,
		}
	}
}
