use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio_util::sync::CancellationToken;

use super::{AcmeClient, CertInfo, CertStore};
use crate::config::TlsMode;
use crate::dns::DnsSync;

const CHECK_EVERY: Duration = Duration::from_secs(12 * 60 * 60);
const MANUAL_CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
const FIRST_RETRY: Duration = Duration::from_secs(5 * 60);
const MAX_RETRY: Duration = Duration::from_secs(6 * 60 * 60);
const DAY: i64 = 24 * 60 * 60;

pub struct Renewal {
	pub store: CertStore,
	pub mode: TlsMode,
	pub names: Vec<String>,
	pub renew_before_days: u32,
	pub acme: Option<(AcmeClient, Arc<DnsSync>)>,
}

impl Renewal {
	fn due(&self, current: Option<&CertInfo>) -> bool {
		let window = i64::from(self.renew_before_days) * DAY;
		current.is_none_or(|info| !info.covers(&self.names) || info.expires_within(crate::registry::now(), window))
	}

	async fn renew(&self) -> Result<CertInfo, String> {
		let Some((client, dns)) = &self.acme else {
			return Err("ACME is not configured".to_owned());
		};
		let (chain, key) = client.issue(&self.names, dns).await.map_err(|error| error.to_string())?;
		self.store.install(&chain, &key).map_err(|error| error.to_string())
	}
}

/// Keeps the certificate current: ACME renews it before it expires, and manual mode reloads the
/// files after they change. Self-signed certificates need nothing.
pub fn spawn_renewal(renewal: Renewal, shutdown: CancellationToken) {
	tokio::spawn(async move {
		match renewal.mode {
			TlsMode::Acme => acme_loop(renewal, shutdown).await,
			TlsMode::Manual => manual_loop(renewal, shutdown).await,
			TlsMode::SelfSigned => {}
		}
	});
}

async fn acme_loop(renewal: Renewal, shutdown: CancellationToken) {
	let mut current = renewal.store.load();
	let mut retry = FIRST_RETRY;
	loop {
		let wait = if renewal.due(current.as_ref()) {
			match renewal.renew().await {
				Ok(info) => {
					tracing::info!(names = ?info.names, not_after = info.not_after, "installed a new certificate");
					current = Some(info);
					retry = FIRST_RETRY;
					CHECK_EVERY
				}
				Err(error) => {
					tracing::error!(%error, retry_in = ?retry, "could not renew the certificate");
					let wait = retry;
					retry = (retry * 2).min(MAX_RETRY);
					wait
				}
			}
		} else {
			CHECK_EVERY
		};
		tokio::select! {
			() = shutdown.cancelled() => return,
			() = tokio::time::sleep(wait) => {}
		}
	}
}

async fn manual_loop(renewal: Renewal, shutdown: CancellationToken) {
	let mut seen: Option<SystemTime> = renewal.store.modified();
	if renewal.store.load().is_none() {
		tracing::warn!(dir = %renewal.store.dir().display(), "no certificate yet; place fullchain.pem and privkey.pem there");
	}
	loop {
		tokio::select! {
			() = shutdown.cancelled() => return,
			() = tokio::time::sleep(MANUAL_CHECK_EVERY) => {}
		}
		let modified = renewal.store.modified();
		if modified.is_some() && modified != seen {
			seen = modified;
			if let Some(info) = renewal.store.load() {
				tracing::info!(names = ?info.names, "reloaded the certificate");
			}
		}
	}
}
