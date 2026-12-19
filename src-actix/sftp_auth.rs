use std::net::SocketAddr;
use std::sync::Arc;

use async_trait::async_trait;
use obsidian_auth::{ClientInfo, Permission, SftpLogin as Credentials};
use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_activity::{Action, Actor, NewActivity, Source};
use obsidian_sftp::{FileChange, SftpAccess, SftpAuth, SftpInstance, SftpLogin};
use sqlx::FromRow;
use tracing::{debug, warn};

use crate::email;
use crate::routes::files::util::display_path;
use crate::state::AppState;

const CLIENT_NAME: &str = "SFTP";

#[derive(FromRow)]
struct InstanceRow {
	id: InstanceId,
	name: String,
}

/// Accepts a registered SSH key, the account password, or an API token owned by `username`. Passwords follow the panel's login rules, including its
/// rate limit. API tokens skip the limit, because clients open many connections at once and tokens can't be guessed.
pub struct PanelSftpAuth {
	state: AppState,
}

impl PanelSftpAuth {
	pub fn new(state: AppState) -> Self {
		Self { state }
	}

	fn accept(&self, result: Result<Credentials>, peer: SocketAddr) -> Option<Arc<dyn SftpLogin>> {
		match result {
			Ok(credentials) => {
				let ip = peer.ip().to_canonical().to_string();
				Some(Arc::new(PanelSftpLogin { state: self.state.clone(), credentials, ip }))
			}
			Err(CommonError::Unauthorized(reason)) => {
				debug!(reason, "sftp sign-in refused");
				None
			}
			Err(error) => {
				warn!(%error, "sftp authentication error");
				None
			}
		}
	}

	async fn verify_key(&self, username: &str, fingerprint: &str, peer: SocketAddr) -> Result<Credentials> {
		let client = ClientInfo { ip: peer.ip().to_canonical().to_string(), user_agent: Some(CLIENT_NAME.to_owned()) };
		self.state.auth.sftp_key_login(username, fingerprint, &client).await
	}

	async fn verify(&self, username: &str, secret: &str, peer: SocketAddr) -> Result<Credentials> {
		let ip = peer.ip().to_canonical();
		let client = ClientInfo { ip: ip.to_string(), user_agent: Some(CLIENT_NAME.to_owned()) };
		if let Some(login) = self.state.auth.sftp_token_login(username, secret, &client).await? {
			return Ok(login);
		}
		if !self.state.login_limiter.allow(ip) {
			return Err(CommonError::Unauthorized("too many sign-in attempts".into()));
		}
		let smtp = email::effective_smtp(&self.state).await.map_err(|error| CommonError::Other(error.to_string()))?;
		self.state.auth.sftp_password_login(username, secret, &client, smtp.is_some()).await
	}
}

#[async_trait]
impl SftpAuth for PanelSftpAuth {
	async fn authenticate(&self, username: &str, password: &str, peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>> {
		let peer = peer?;
		let result = self.verify(username, password, peer).await;
		self.accept(result, peer)
	}

	async fn accepts_key(&self, username: &str, fingerprint: &str) -> bool {
		self.state.auth.ssh_key_registered(username, fingerprint).await.unwrap_or_else(|error| {
			warn!(%error, "sftp key lookup failed");
			false
		})
	}

	async fn authenticate_key(&self, username: &str, fingerprint: &str, peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>> {
		let peer = peer?;
		let result = self.verify_key(username, fingerprint, peer).await;
		self.accept(result, peer)
	}
}

struct PanelSftpLogin {
	state: AppState,
	credentials: Credentials,
	ip: String,
}

impl PanelSftpLogin {
	async fn visible_instances(&self) -> Result<SftpAccess> {
		let Some(user) = self.state.auth.revalidate_sftp(&self.credentials).await? else {
			return Ok(SftpAccess::Revoked);
		};
		let rows: Vec<InstanceRow> = sqlx::query_as("SELECT id, name FROM instances ORDER BY id")
			.fetch_all(self.state.db.pool())
			.await?;
		let mut instances = Vec::with_capacity(rows.len());
		for row in rows {
			let Ok(perms) = self.state.auth.instance_permission(&user, row.id).await else { continue };
			if perms.contains(Permission::FILES_SFTP) {
				instances.push(SftpInstance {
					id: row.id,
					root: self.state.paths.instance_dir(row.id),
					name: row.name,
					perms: perms.bits(),
				});
			}
		}
		Ok(SftpAccess::Granted(instances))
	}
}

#[async_trait]
impl SftpLogin for PanelSftpLogin {
	async fn access(&self) -> SftpAccess {
		self.visible_instances().await.unwrap_or_else(|error| {
			warn!(%error, "failed to load sftp instances");
			SftpAccess::Unknown
		})
	}

	fn record(&self, instance: InstanceId, change: FileChange) {
		let user = &self.credentials.user;
		let actor = Actor::user(user.id, user.username.clone(), Source::Sftp, Some(self.ip.clone()));
		let (action, path, details) = match change {
			FileChange::Written(path) => (Action::FilesWrite, path, String::new()),
			FileChange::CreatedDir(path) => (Action::FilesMkdir, path, String::new()),
			FileChange::Removed(path) => (Action::FilesDelete, path, String::new()),
			FileChange::Renamed { from, to } => (Action::FilesRename, to, format!("From {}", display_path(&from))),
		};
		let entry = NewActivity::new(instance, actor, action).target(display_path(&path)).details(details);
		self.state.activity.record(entry);
	}
}
