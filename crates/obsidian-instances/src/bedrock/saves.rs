//! Bedrock Dedicated Server has no `save-off`. `save hold` stops it writing the world, `save query` answers once the
//! files are safe to copy, and `save resume` lets it write again.

use std::time::Duration;

use obsidian_common::{InstanceId, Result};
use tokio::sync::broadcast;
use tokio::time::Instant;

use crate::live::ConsoleLine;
use crate::manager::InstanceManager;

const HOLD: &str = "save hold";
pub(crate) const RESUME: &str = "save resume";
const QUERY: &str = "save query";
const READY: &str = "Data saved. Files are now ready to be copied.";
const QUERY_EVERY: Duration = Duration::from_secs(1);

fn is_ready(line: &str) -> bool {
	line.contains(READY)
}

async fn wait_ready(console: &mut broadcast::Receiver<ConsoleLine>, id: InstanceId, until: Instant) -> Option<bool> {
	loop {
		let line = match tokio::time::timeout_at(until, console.recv()).await {
			Err(_) => return Some(false),
			Ok(Ok(line)) => line,
			Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
			Ok(Err(broadcast::error::RecvError::Closed)) => return None,
		};
		if line.instance == id && is_ready(&line.text) {
			return Some(true);
		}
	}
}

impl InstanceManager {
	/// Holds saving and asks until the server says the files are ready, or `limit` passes.
	pub(crate) async fn hold_bedrock_saves(&self, id: InstanceId, limit: Duration) -> Result<bool> {
		let mut console = self.console_lines();
		self.send_command(id, HOLD).await?;
		let deadline = Instant::now() + limit;
		while Instant::now() < deadline {
			self.send_command(id, QUERY).await?;
			match wait_ready(&mut console, id, (Instant::now() + QUERY_EVERY).min(deadline)).await {
				Some(true) => return Ok(true),
				Some(false) => {}
				None => return Ok(false),
			}
		}
		Ok(false)
	}
}

#[cfg(test)]
mod tests {
	use super::is_ready;

	#[test]
	fn the_ready_reply_is_recognised() {
		assert!(is_ready("[2026-12-19 10:00:00:123 INFO] Data saved. Files are now ready to be copied."));
		assert!(!is_ready("[2026-12-19 10:00:00:123 INFO] A previous save has not been completed."));
	}
}
