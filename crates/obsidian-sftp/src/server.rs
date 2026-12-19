use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{CommonError, Result};
use russh::keys::{Algorithm, HashAlg, PrivateKey, ssh_key::LineEnding};
use russh::server::{Auth, Config, Handler, Msg, PublicKeyOffer, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId, Disconnect, MethodKind, MethodSet};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::task::{JoinHandle, JoinSet};
use tracing::{debug, warn};

use crate::auth::{SftpAccess, SftpAuth, SftpLogin};
use crate::session::SftpSession;

const SFTP_SUBSYSTEM: &str = "sftp";
const REVALIDATE_INTERVAL: Duration = Duration::from_secs(5);
const INACTIVITY_TIMEOUT: Duration = Duration::from_secs(600);

#[derive(Debug)]
pub struct SftpServer {
	addr: SocketAddr,
	task: JoinHandle<()>,
}

impl SftpServer {
	/// Serves SFTP on `addr`, creating the Ed25519 host key at `host_key` on first start.
	pub async fn start(addr: SocketAddr, host_key: impl AsRef<Path>, auth: Arc<dyn SftpAuth>) -> Result<Self> {
		let key = load_or_create_host_key(host_key.as_ref()).await?;
		let listener = TcpListener::bind(addr).await?;
		let addr = listener.local_addr()?;
		let config = Arc::new(Config {
			keys: vec![key],
			methods: MethodSet::from(&[MethodKind::PublicKey, MethodKind::Password][..]),
			inactivity_timeout: Some(INACTIVITY_TIMEOUT),
			..Config::default()
		});
		let mut server = SshServer { auth };
		let task = tokio::spawn(async move {
			if let Err(error) = server.run_on_socket(config, &listener).await {
				warn!(%error, "sftp server stopped");
			}
		});
		Ok(Self { addr, task })
	}

	pub fn addr(&self) -> SocketAddr {
		self.addr
	}

	pub fn is_finished(&self) -> bool {
		self.task.is_finished()
	}

	pub fn stop(&self) {
		self.task.abort();
	}
}

async fn load_or_create_host_key(path: &Path) -> Result<PrivateKey> {
	match tokio::fs::read_to_string(path).await {
		Ok(pem) => PrivateKey::from_openssh(pem).map_err(|e| CommonError::Other(format!("invalid sftp host key: {e}"))),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
			let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)
				.map_err(|e| CommonError::Other(format!("could not generate sftp host key: {e}")))?;
			let pem = key
				.to_openssh(LineEnding::LF)
				.map_err(|e| CommonError::Other(format!("could not encode sftp host key: {e}")))?;
			let mut options = tokio::fs::OpenOptions::new();
			options.write(true).create_new(true);
			#[cfg(unix)]
			options.mode(0o600);
			options.open(path).await?.write_all(pem.as_bytes()).await?;
			Ok(key)
		}
		Err(error) => Err(error.into()),
	}
}

async fn until_revoked(login: Arc<dyn SftpLogin>) {
	loop {
		tokio::time::sleep(REVALIDATE_INTERVAL).await;
		if matches!(login.access().await, SftpAccess::Revoked) {
			return;
		}
	}
}

#[derive(Clone)]
struct SshServer {
	auth: Arc<dyn SftpAuth>,
}

impl russh::server::Server for SshServer {
	type Handler = SshSession;

	fn new_client(&mut self, peer: Option<SocketAddr>) -> SshSession {
		debug!(?peer, "sftp client connected");
		SshSession { auth: Arc::clone(&self.auth), peer, login: None, channel: None, watch: JoinSet::new() }
	}
}

struct SshSession {
	auth: Arc<dyn SftpAuth>,
	peer: Option<SocketAddr>,
	login: Option<Arc<dyn SftpLogin>>,
	channel: Option<Channel<Msg>>,
	/// Stops with the connection, because dropping a JoinSet aborts its tasks.
	watch: JoinSet<()>,
}

impl Handler for SshSession {
	type Error = russh::Error;

	async fn auth_password(&mut self, user: &str, password: &str) -> std::result::Result<Auth, Self::Error> {
		match self.auth.authenticate(user, password, self.peer).await {
			Some(login) => {
				self.login = Some(login);
				Ok(Auth::Accept)
			}
			None => Ok(Auth::reject()),
		}
	}

	async fn auth_publickey_offered(&mut self, user: &str, offer: PublicKeyOffer<'_>) -> std::result::Result<Auth, Self::Error> {
		if is_sha1_rsa(offer.algorithm) {
			return Ok(Auth::reject());
		}
		let fingerprint = offer.public_key.fingerprint(HashAlg::Sha256).to_string();
		Ok(if self.auth.accepts_key(user, &fingerprint).await { Auth::Accept } else { Auth::reject() })
	}

	async fn auth_publickey(&mut self, user: &str, key: VerifiedPublicKey<'_>) -> std::result::Result<Auth, Self::Error> {
		if is_sha1_rsa(key.algorithm) {
			return Ok(Auth::reject());
		}
		let fingerprint = key.public_key.fingerprint(HashAlg::Sha256).to_string();
		match self.auth.authenticate_key(user, &fingerprint, self.peer).await {
			Some(login) => {
				self.login = Some(login);
				Ok(Auth::Accept)
			}
			None => Ok(Auth::reject()),
		}
	}

	async fn channel_open_session(
		&mut self,
		channel: Channel<Msg>,
		reply: russh::server::ChannelOpenHandle,
		_session: &mut Session,
	) -> std::result::Result<(), Self::Error> {
		self.channel = Some(channel);
		reply.accept().await;
		Ok(())
	}

	async fn subsystem_request(
		&mut self,
		channel_id: ChannelId,
		name: &str,
		session: &mut Session,
	) -> std::result::Result<(), Self::Error> {
		let channel = self.channel.take();
		match (name == SFTP_SUBSYSTEM, channel, self.login.clone()) {
			(true, Some(channel), Some(login)) => {
				session.channel_success(channel_id)?;
				let handle = session.handle();
				let watched = Arc::clone(&login);
				self.watch.spawn(async move {
					until_revoked(watched).await;
					let reason = "the sign-in is no longer valid".to_owned();
					let _ = handle.disconnect(Disconnect::ByApplication, reason, String::new()).await;
				});
				russh_sftp::server::run(channel.into_stream(), SftpSession::new(login)).await;
			}
			_ => session.channel_failure(channel_id)?,
		}
		Ok(())
	}
}

fn is_sha1_rsa(algorithm: &Algorithm) -> bool {
	matches!(algorithm, Algorithm::Rsa { hash: None })
}

/// The `SHA256:...` fingerprint clients are shown for the host key stored at `path`, or `None` while it does not exist yet.
pub async fn host_key_fingerprint(path: impl AsRef<Path>) -> Option<String> {
	let pem = tokio::fs::read_to_string(path).await.ok()?;
	let key = PrivateKey::from_openssh(pem).ok()?;
	Some(key.public_key().fingerprint(HashAlg::Sha256).to_string())
}
