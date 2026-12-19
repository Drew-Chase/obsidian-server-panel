use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use obsidian_auth::{Permission, generate_token};
use obsidian_common::InstanceId;
use obsidian_sftp::{FileChange, SftpAccess, SftpAuth, SftpInstance, SftpLogin, SftpServer};
use russh::client::{self, Handle};
use russh::keys::{Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileAttributes;
use tokio::io::AsyncWriteExt;

const USER: &str = "drew";
static PASSWORD: LazyLock<String> = LazyLock::new(generate_token);

#[derive(Clone)]
struct StaticAuth {
	access: Arc<Mutex<SftpAccess>>,
	changes: Arc<Mutex<Vec<(InstanceId, FileChange)>>>,
	key: Arc<Mutex<Option<String>>>,
}

impl StaticAuth {
	fn new(instances: Vec<SftpInstance>) -> Self {
		Self { access: Arc::new(Mutex::new(SftpAccess::Granted(instances))), changes: Arc::default(), key: Arc::default() }
	}

	fn set(&self, access: SftpAccess) {
		*self.access.lock().unwrap() = access;
	}

	fn take_changes(&self) -> Vec<(InstanceId, FileChange)> {
		std::mem::take(&mut *self.changes.lock().unwrap())
	}
}

#[async_trait]
impl SftpAuth for StaticAuth {
	async fn authenticate(&self, username: &str, password: &str, _peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>> {
		(username == USER && password == PASSWORD.as_str()).then(|| Arc::new(self.clone()) as Arc<dyn SftpLogin>)
	}

	async fn accepts_key(&self, username: &str, fingerprint: &str) -> bool {
		username == USER && self.key.lock().unwrap().as_deref() == Some(fingerprint)
	}

	async fn authenticate_key(&self, username: &str, fingerprint: &str, _peer: Option<SocketAddr>) -> Option<Arc<dyn SftpLogin>> {
		self.accepts_key(username, fingerprint).await.then(|| Arc::new(self.clone()) as Arc<dyn SftpLogin>)
	}
}

#[async_trait]
impl SftpLogin for StaticAuth {
	async fn access(&self) -> SftpAccess {
		self.access.lock().unwrap().clone()
	}

	fn record(&self, instance: InstanceId, change: FileChange) {
		self.changes.lock().unwrap().push((instance, change));
	}
}

struct Client;

impl client::Handler for Client {
	type Error = russh::Error;

	async fn check_server_key(&mut self, _key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
		Ok(true)
	}
}

async fn login(addr: SocketAddr, password: &str) -> Option<(Handle<Client>, SftpSession)> {
	let mut session = client::connect(Arc::new(client::Config::default()), addr, Client).await.ok()?;
	if !session.authenticate_password(USER, password).await.ok()?.success() {
		return None;
	}
	let channel = session.channel_open_session().await.ok()?;
	channel.request_subsystem(true, "sftp").await.ok()?;
	let sftp = SftpSession::new(channel.into_stream()).await.ok()?;
	Some((session, sftp))
}

fn instance(id: i64, name: &str, root: &Path, permissions: Permission) -> SftpInstance {
	SftpInstance { id, name: name.into(), root: root.to_path_buf(), perms: permissions.bits() }
}

#[tokio::test]
async fn serves_only_accessible_instances() {
	let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sftp-e2e");
	let _ = std::fs::remove_dir_all(&base);
	let writable = base.join("instances").join("7");
	let readonly = base.join("instances").join("8");
	std::fs::create_dir_all(&writable).unwrap();
	std::fs::create_dir_all(&readonly).unwrap();
	std::fs::write(writable.join("hello.txt"), b"hi").unwrap();

	let full = Permission::FILES_READ | Permission::FILES_WRITE | Permission::FILES_DELETE | Permission::FILES_SFTP;
	let mut instances = vec![
		instance(7, "Survival", &writable, full),
		instance(8, "Archive", &readonly, Permission::FILES_READ | Permission::FILES_SFTP),
		instance(9, "Hidden", &readonly, Permission::FILES_READ),
	];
	let auth = Arc::new(StaticAuth::new(instances.clone()));
	let server = SftpServer::start("127.0.0.1:0".parse().unwrap(), base.join("host_key"), auth.clone())
		.await
		.unwrap();

	assert!(login(server.addr(), &generate_token()).await.is_none());
	let (_session, sftp) = login(server.addr(), PASSWORD.as_str()).await.expect("valid login");

	let roots: Vec<String> = sftp.read_dir("/").await.unwrap().map(|e| e.file_name()).collect();
	assert_eq!(roots.len(), 2, "instance without files.sftp must stay hidden: {roots:?}");
	assert!(roots.contains(&"Survival-7".to_owned()));

	let fresh = base.join("instances").join("10");
	std::fs::create_dir_all(&fresh).unwrap();
	instances.push(instance(10, "Fresh", &fresh, full));
	auth.set(SftpAccess::Granted(instances));
	tokio::time::sleep(Duration::from_millis(2100)).await;
	let roots: Vec<String> = sftp.read_dir("/").await.unwrap().map(|e| e.file_name()).collect();
	assert!(roots.contains(&"Fresh-10".to_owned()), "instance created after login must appear: {roots:?}");
	sftp.metadata("/Fresh-10").await.expect("new instance must be addressable without reconnecting");

	let files: Vec<String> = sftp.read_dir("/Survival-7").await.unwrap().map(|e| e.file_name()).collect();
	assert_eq!(files, ["hello.txt"]);
	assert_eq!(sftp.read("/Survival-7/hello.txt").await.unwrap(), b"hi");

	sftp.write("/Survival-7/new.txt", b"data").await.unwrap();
	assert_eq!(std::fs::read(writable.join("new.txt")).unwrap(), b"data");

	sftp.create_dir("/Survival-7/world").await.unwrap();
	sftp.rename("/Survival-7/new.txt", "/Survival-7/world/moved.txt").await.unwrap();
	assert!(sftp.rename("/Survival-7/hello.txt", "/Survival-7/world/moved.txt").await.is_err());
	let truncate = FileAttributes { size: Some(1), ..FileAttributes::empty() };
	sftp.set_metadata("/Survival-7/world/moved.txt", truncate).await.unwrap();
	assert_eq!(std::fs::read(writable.join("world/moved.txt")).unwrap(), b"d");
	assert!(sftp.remove_file("/Archive-8/hello.txt").await.is_err());
	sftp.remove_file("/Survival-7/world/moved.txt").await.unwrap();
	sftp.remove_dir("/Survival-7/world").await.unwrap();
	assert!(sftp.remove_dir("/Survival-7").await.is_err());
	assert_eq!(
		auth.take_changes(),
		[
			(7, FileChange::Written("new.txt".into())),
			(7, FileChange::CreatedDir("world".into())),
			(7, FileChange::Renamed { from: "new.txt".into(), to: "world/moved.txt".into() }),
			(7, FileChange::Written("world/moved.txt".into())),
			(7, FileChange::Removed("world/moved.txt".into())),
			(7, FileChange::Removed("world".into())),
		]
	);

	assert!(sftp.write("/Archive-8/blocked.txt", b"nope").await.is_err());
	assert!(sftp.read("/Survival-7/../../../etc/passwd").await.is_err());
	assert!(sftp.read("/Hidden-9/anything").await.is_err());

	server.stop();
}

#[tokio::test]
async fn losing_access_stops_open_files_and_ends_the_connection() {
	let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sftp-revoke");
	let _ = std::fs::remove_dir_all(&base);
	std::fs::create_dir_all(base.join("7")).unwrap();
	let full = Permission::FILES_READ | Permission::FILES_WRITE | Permission::FILES_SFTP;
	let auth = Arc::new(StaticAuth::new(vec![instance(7, "Survival", &base.join("7"), full)]));
	let server = SftpServer::start("127.0.0.1:0".parse().unwrap(), base.join("host_key"), auth.clone()).await.unwrap();
	let (session, sftp) = login(server.addr(), PASSWORD.as_str()).await.expect("valid login");

	let mut open = sftp.create("/Survival-7/open.txt").await.unwrap();
	open.write_all(b"before").await.unwrap();
	open.flush().await.unwrap();
	auth.set(SftpAccess::Granted(Vec::new()));
	tokio::time::sleep(Duration::from_millis(2100)).await;
	let late = async {
		open.write_all(b"after").await?;
		open.flush().await
	};
	assert!(late.await.is_err(), "an open file must not outlive the permission");
	assert_eq!(std::fs::read(base.join("7/open.txt")).unwrap(), b"before");
	assert!(!session.is_closed());

	auth.set(SftpAccess::Revoked);
	tokio::time::sleep(Duration::from_secs(6)).await;
	assert!(session.is_closed(), "revoked credentials must end the connection");
	server.stop();
}

#[tokio::test]
async fn a_taken_port_fails_without_panicking_and_binds_once_freed() {
	let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sftp-taken-port");
	let _ = std::fs::remove_dir_all(&base);
	std::fs::create_dir_all(&base).unwrap();
	let holder = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = holder.local_addr().unwrap();
	let auth = Arc::new(StaticAuth::new(Vec::new()));

	assert!(SftpServer::start(addr, base.join("host_key"), auth.clone()).await.is_err());

	drop(holder);
	let server = SftpServer::start(addr, base.join("host_key"), auth).await.expect("port is free again");
	assert!(!server.is_finished());
	server.stop();
	tokio::time::sleep(Duration::from_millis(50)).await;
	assert!(server.is_finished());
}

#[tokio::test]
async fn signs_in_with_a_registered_key_only() {
	let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("sftp-key");
	let _ = std::fs::remove_dir_all(&base);
	std::fs::create_dir_all(base.join("7")).unwrap();
	let auth = Arc::new(StaticAuth::new(vec![instance(7, "Survival", &base.join("7"), Permission::FILES_READ | Permission::FILES_SFTP)]));
	let server = SftpServer::start("127.0.0.1:0".parse().unwrap(), base.join("host_key"), auth.clone()).await.unwrap();

	let registered = Arc::new(PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap());
	let stranger = Arc::new(PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap());
	*auth.key.lock().unwrap() = Some(registered.public_key().fingerprint(HashAlg::Sha256).to_string());

	let addr = server.addr();
	let attempt = |user: &'static str, key: Arc<PrivateKey>| async move {
		let mut session = client::connect(Arc::new(client::Config::default()), addr, Client).await.unwrap();
		session.authenticate_publickey(user, PrivateKeyWithHashAlg::new(key, None)).await.unwrap().success()
	};
	assert!(attempt(USER, Arc::clone(&registered)).await);
	assert!(!attempt(USER, stranger).await, "a key nobody registered must be refused");
	assert!(!attempt("someone-else", registered).await, "a key belongs to one user");

	let host_key = obsidian_sftp::host_key_fingerprint(base.join("host_key")).await.unwrap();
	assert!(host_key.starts_with("SHA256:"));
	server.stop();
}
