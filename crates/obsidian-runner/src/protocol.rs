use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};

use obsidian_common::Result;

/// Bump when either side gains a message or field the other must understand.
/// Runners from before versioning report nothing and count as `LEGACY_PROTOCOL`.
pub const PROTOCOL_VERSION: u32 = 2;
pub const READY_PROTOCOL: u32 = 2;
pub const LEGACY_PROTOCOL: u32 = 0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
	Command { line: String },
	Stop { timeout_secs: u64 },
	Kill,
	Status,
	Subscribe {
		backlog: bool,
		#[serde(default)]
		protocol: u32,
	},
	Ready,
}

impl ClientMsg {
	/// Runners older than this drop the connection on the message, so the panel must not send it to them.
	pub fn min_protocol(&self) -> u32 {
		match self {
			Self::Command { .. } | Self::Stop { .. } | Self::Kill | Self::Status | Self::Subscribe { .. } => LEGACY_PROTOCOL,
			Self::Ready => READY_PROTOCOL,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
	Starting,
	Running,
	Stopping,
	Stopped,
	Crashed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunnerInfo {
	pub protocol: u32,
	pub build: String,
	/// The server was started confined to its folder. Runners from before isolation report nothing.
	#[serde(default)]
	pub sandboxed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunnerMsg {
	Backlog {
		lines: Vec<String>,
	},
	Line {
		text: String,
	},
	Status {
		state: RunState,
		pid: Option<u32>,
		started_at: Option<DateTime<Utc>>,
		#[serde(default, skip_serializing_if = "Option::is_none")]
		runner: Option<RunnerInfo>,
	},
	Exited {
		code: Option<i32>,
	},
}

impl RunnerMsg {
	/// Panels older than this end their subscription on the message, so runners must not send it to them.
	pub fn min_protocol(&self) -> u32 {
		match self {
			Self::Backlog { .. } | Self::Line { .. } | Self::Status { .. } | Self::Exited { .. } => LEGACY_PROTOCOL,
		}
	}
}

pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>> {
	let mut line = serde_json::to_vec(message)?;
	line.push(b'\n');
	Ok(line)
}

pub async fn write_message<W, T>(writer: &mut W, message: &T) -> Result<()>
where
	W: AsyncWrite + Unpin,
	T: Serialize,
{
	writer.write_all(&encode(message)?).await?;
	writer.flush().await?;
	Ok(())
}

/// Lines that do not decode are skipped, so a peer from a newer build can add messages without ending the connection.
pub async fn read_message<R, T>(reader: &mut R) -> Result<Option<T>>
where
	R: AsyncBufRead + Unpin,
	T: for<'de> Deserialize<'de>,
{
	let mut line = String::new();
	loop {
		line.clear();
		if reader.read_line(&mut line).await? == 0 {
			return Ok(None);
		}
		match serde_json::from_str(line.trim_end()) {
			Ok(message) => return Ok(Some(message)),
			Err(error) => tracing::debug!(%error, "skipped a runner message this build does not understand"),
		}
	}
}

#[cfg(test)]
mod tests;
