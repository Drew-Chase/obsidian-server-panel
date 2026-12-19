use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use obsidian_sftp::SftpServer;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::sftp_auth::PanelSftpAuth;
use crate::state::AppState;

const HOST_KEY_FILE: &str = "sftp_host_key";
const RETRY_INTERVAL: Duration = Duration::from_secs(30);

static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn is_running() -> bool {
	RUNNING.load(Ordering::Relaxed)
}

pub struct SftpSupervisor {
	task: JoinHandle<()>,
	server: Arc<Mutex<Option<SftpServer>>>,
}

impl SftpSupervisor {
	pub fn spawn(state: AppState, addr: SocketAddr) -> Option<Self> {
		if addr.port() == 0 {
			return None;
		}
		let server = Arc::new(Mutex::new(None));
		let task = tokio::spawn(supervise(state, addr, Arc::clone(&server)));
		Some(Self { task, server })
	}

	pub fn stop(&self) {
		self.task.abort();
		if let Some(server) = self.server.lock().unwrap_or_else(|e| e.into_inner()).take() {
			server.stop();
		}
		RUNNING.store(false, Ordering::Relaxed);
	}
}

async fn supervise(state: AppState, addr: SocketAddr, slot: Arc<Mutex<Option<SftpServer>>>) {
	let host_key = state.paths.data_dir.join(HOST_KEY_FILE);
	let mut reported = false;
	loop {
		let auth = Arc::new(PanelSftpAuth::new(state.clone()));
		match SftpServer::start(addr, &host_key, auth).await {
			Ok(server) => {
				info!("SFTP server listening on {}", server.addr());
				*slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(server);
				RUNNING.store(true, Ordering::Relaxed);
				if reported {
					let body = format!("The SFTP server is now listening on {addr}.");
					notify(&state, "The SFTP server is running", &body).await;
				}
				return;
			}
			Err(error) => {
				warn!(%error, %addr, "SFTP server could not start, retrying");
				if !reported {
					reported = true;
					let body = format!(
						"The SFTP server could not start on {addr}: {error}. The panel keeps running and tries again every {} seconds. \
						 Free the port or change OBSIDIAN_SFTP_PORT.",
						RETRY_INTERVAL.as_secs()
					);
					notify(&state, "The SFTP server could not start", &body).await;
				}
			}
		}
		tokio::time::sleep(RETRY_INTERVAL).await;
	}
}

async fn notify(state: &AppState, title: &str, body: &str) {
	if let Err(error) = state.auth.notify_admins("sftp", title, body).await {
		warn!(%error, "could not notify the administrators about SFTP");
	}
}
