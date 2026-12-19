mod cache;
pub mod redirect;
pub mod settings;
pub mod status;
#[cfg(test)]
mod tests;

use std::io;
use std::path::PathBuf;

use color_eyre::Result;
use futures_util::StreamExt;
use rustls_acme::acme::ACME_TLS_ALPN_NAME;
use rustls_acme::rustls::ServerConfig;
use rustls_acme::{AcmeConfig, AcmeState, EventOk};

use settings::AcmeSettings;
use crate::state::AppState;
pub use status::HttpsStatus;

const CACHE_DIR: &str = "acme";

pub struct TlsListener {
	pub port: u16,
	pub config: ServerConfig,
	pub renewals: Renewals,
}

/// The ordering and renewal loop, started once the HTTPS listener is bound.
pub struct Renewals(AcmeState<io::Error>);

impl Renewals {
	pub fn spawn(self, state: &AppState) {
		if let Some(acme) = &state.config.acme {
			let directory = if acme.staging { "Let's Encrypt staging" } else { "Let's Encrypt" };
			tracing::info!("ordering HTTPS certificates for {} from {directory}", acme.domain.join(", "));
		}
		actix_web::rt::spawn(drive(self.0, state.clone()));
	}
}

/// Prepares the certificate store and the TLS settings for the HTTPS listener. Renewals start only after it is bound,
/// because Let's Encrypt checks the TLS-ALPN-01 challenge through it.
pub fn prepare(state: &AppState) -> Result<Option<TlsListener>> {
	let (Some(acme), Some(port)) = (&state.config.acme, state.config.https_port) else {
		return Ok(None);
	};
	let dir = state.paths.data_dir().join(CACHE_DIR);
	Ok(Some(listener(acme, port, dir, state.https.clone())?))
}

fn listener(acme: &AcmeSettings, port: u16, dir: PathBuf, status: HttpsStatus) -> io::Result<TlsListener> {
	cache::prepare(&dir)?;
	let acme_state = AcmeConfig::new(&acme.domain)
		.contact(acme.contact())
		.directory_lets_encrypt(!acme.staging)
		.cache(cache::ObservedCache::new(dir, status))
		.state();
	let mut config = (*acme_state.default_rustls_config()).clone();
	config.alpn_protocols = vec![ACME_TLS_ALPN_NAME.to_vec()];
	Ok(TlsListener { port, config, renewals: Renewals(acme_state) })
}

async fn drive(mut acme: AcmeState<io::Error>, state: AppState) {
	while let Some(event) = acme.next().await {
		match event {
			Ok(EventOk::DeployedNewCert) => {
				state.https.deployed();
				tracing::info!("deployed a new HTTPS certificate");
			}
			Ok(EventOk::DeployedCachedCert) => {
				state.https.deployed();
				tracing::info!("deployed the stored HTTPS certificate");
			}
			Ok(EventOk::CertCacheStore | EventOk::AccountCacheStore) => {}
			Err(error) => {
				let error = error.to_string();
				tracing::warn!(%error, "could not get an HTTPS certificate; retrying with back-off");
				if state.https.failed(error.clone()) {
					announce_failure(&state, &error).await;
				}
			}
		}
	}
}

async fn announce_failure(state: &AppState, error: &str) {
	let body = format!(
		"The panel could not get or renew its HTTPS certificate and keeps retrying. Make sure the domain points at this \
		 machine and port 443 reaches the panel's HTTPS port. Error: {error}"
	);
	if let Err(error) = state.auth.notify_admins("https", "HTTPS certificate request failed", &body).await {
		tracing::warn!(%error, "could not notify the administrators about the HTTPS certificate");
	}
}
