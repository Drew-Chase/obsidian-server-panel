use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use obsidian_common::InstanceId;

#[derive(Debug, Clone)]
pub struct SftpInstance {
	pub id: InstanceId,
	pub name: String,
	pub root: PathBuf,
	pub perms: u32,
}

#[async_trait]
pub trait SftpAuth: Send + Sync {
	async fn authenticate(&self, username: &str, password: &str, peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>>;

	/// Answers a key offer before the client signs, so clients skip keys that would be refused without unlocking or signing with them.
	async fn accepts_key(&self, username: &str, fingerprint: &str) -> bool;

	/// `fingerprint` is the OpenSSH `SHA256:...` form of a key whose signature the server has already verified.
	async fn authenticate_key(&self, username: &str, fingerprint: &str, peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>>;
}

/// Paths are relative to the server folder and use `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChange {
	Written(String),
	CreatedDir(String),
	Removed(String),
	Renamed { from: String, to: String },
}

#[derive(Debug, Clone)]
pub enum SftpAccess {
	Granted(Vec<SftpInstance>),
	/// The credentials the connection signed in with no longer work.
	Revoked,
	/// The lookup failed for a moment, so the last known answer still holds.
	Unknown,
}

/// One signed-in connection.
#[async_trait]
pub trait SftpLogin: Send + Sync {
	/// Re-read while the connection is open, so new servers, changed permissions and revoked credentials apply without reconnecting.
	async fn access(&self) -> SftpAccess;

	/// Called while the client waits for its reply, so it must return quickly.
	fn record(&self, instance: InstanceId, change: FileChange);
}
