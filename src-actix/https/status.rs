use std::sync::{Arc, PoisonError, RwLock};

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;
use x509_parser::pem::Pem;

use super::settings::{AcmeSettings, is_hosted};
use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HttpsMode {
	/// Plain HTTP, or HTTPS from a reverse proxy in front of the panel.
	Off,
	/// The hosting platform terminates TLS for this panel.
	Hosted,
	/// The panel gets and renews its own certificate.
	Acme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CertState {
	/// No certificate yet; the first order is running.
	Pending,
	Active,
	/// The certificate ran out and a new one could not be ordered yet.
	Expired,
	/// No certificate could be ordered. See `last_error`.
	Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertInfo {
	pub issuer: String,
	pub not_before: DateTime<Utc>,
	pub not_after: DateTime<Utc>,
}

impl CertInfo {
	/// The leaf is the first certificate after the private key in the cached PEM bundle.
	pub fn from_pem(bundle: &[u8]) -> Option<Self> {
		let leaf = Pem::iter_from_buffer(bundle).filter_map(Result::ok).find(|pem| pem.label == "CERTIFICATE")?;
		let cert = leaf.parse_x509().ok()?;
		let validity = cert.validity();
		Some(Self {
			issuer: cert.issuer().to_string(),
			not_before: DateTime::from_timestamp(validity.not_before.timestamp(), 0)?,
			not_after: DateTime::from_timestamp(validity.not_after.timestamp(), 0)?,
		})
	}

	/// rustls-acme orders a new certificate once two thirds of the old one's lifetime have passed.
	pub fn renews_at(&self) -> DateTime<Utc> {
		self.not_after - (self.not_after - self.not_before) / 3
	}
}

#[derive(Debug, Default)]
struct Progress {
	cert: Option<CertInfo>,
	last_error: Option<String>,
	last_error_at: Option<DateTime<Utc>>,
}

/// What the Settings page shows about built-in HTTPS. Shared between the ACME task and the API.
#[derive(Clone)]
pub struct HttpsStatus {
	mode: HttpsMode,
	acme: Option<Arc<AcmeSettings>>,
	port: Option<u16>,
	progress: Arc<RwLock<Progress>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HttpsView {
	pub mode: HttpsMode,
	/// The names the certificate covers. Empty unless `mode` is `acme`.
	pub domains: Vec<String>,
	pub email: Option<String>,
	/// Certificates come from Let's Encrypt's staging directory, which browsers do not trust.
	pub staging: bool,
	pub https_port: Option<u16>,
	/// `None` unless `mode` is `acme`.
	pub state: Option<CertState>,
	pub issuer: Option<String>,
	pub not_before: Option<DateTime<Utc>>,
	pub not_after: Option<DateTime<Utc>>,
	pub renews_at: Option<DateTime<Utc>>,
	/// The latest failed order, cleared once a certificate is deployed.
	pub last_error: Option<String>,
	pub last_error_at: Option<DateTime<Utc>>,
}

impl HttpsStatus {
	pub fn new(config: &Config) -> Self {
		let mode = match (&config.acme, is_hosted(config)) {
			(_, true) => HttpsMode::Hosted,
			(Some(_), false) => HttpsMode::Acme,
			(None, false) => HttpsMode::Off,
		};
		Self {
			mode,
			acme: config.acme.clone().map(Arc::new),
			port: config.https_port,
			progress: Arc::default(),
		}
	}

	pub fn observe(&self, bundle: &[u8]) {
		match CertInfo::from_pem(bundle) {
			Some(cert) => self.write().cert = Some(cert),
			None => tracing::warn!("could not read the validity of the HTTPS certificate"),
		}
	}

	pub fn deployed(&self) {
		let mut progress = self.write();
		progress.last_error = None;
		progress.last_error_at = None;
	}

	/// Returns whether this starts a run of failures, so administrators are told once rather than at every retry.
	pub fn failed(&self, error: String) -> bool {
		let mut progress = self.write();
		let first = progress.last_error.is_none();
		progress.last_error = Some(error);
		progress.last_error_at = Some(Utc::now());
		first
	}

	pub fn view(&self) -> HttpsView {
		let progress = self.progress.read().unwrap_or_else(PoisonError::into_inner);
		let acme = self.acme.as_deref();
		let cert = progress.cert.as_ref();
		let state = acme.map(|_| match cert {
			Some(cert) if cert.not_after <= Utc::now() => CertState::Expired,
			Some(_) => CertState::Active,
			None if progress.last_error.is_some() => CertState::Failed,
			None => CertState::Pending,
		});
		HttpsView {
			mode: self.mode,
			domains: acme.map(|acme| acme.domain.clone()).unwrap_or_default(),
			email: acme.and_then(|acme| acme.email.clone()),
			staging: acme.is_some_and(|acme| acme.staging),
			https_port: self.port,
			state,
			issuer: cert.map(|cert| cert.issuer.clone()),
			not_before: cert.map(|cert| cert.not_before),
			not_after: cert.map(|cert| cert.not_after),
			renews_at: cert.map(CertInfo::renews_at),
			last_error: progress.last_error.clone(),
			last_error_at: progress.last_error_at,
		}
	}

	fn write(&self) -> std::sync::RwLockWriteGuard<'_, Progress> {
		self.progress.write().unwrap_or_else(PoisonError::into_inner)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn bundle(days: i64) -> Vec<u8> {
		let mut params = rcgen::CertificateParams::new(vec!["panel.example.com".to_owned()]).expect("params");
		params.not_before = rcgen::date_time_ymd(2020, 1, 1);
		params.not_after = params.not_before + std::time::Duration::from_secs(days as u64 * 86_400);
		params.distinguished_name.push(rcgen::DnType::CommonName, "Test CA");
		let key = rcgen::KeyPair::generate().expect("key");
		let cert = params.self_signed(&key).expect("cert");
		format!("{}\n{}", key.serialize_pem(), cert.pem()).into_bytes()
	}

	fn acme_config() -> Config {
		Config {
			acme: Some(AcmeSettings { domain: vec!["panel.example.com".into()], ..AcmeSettings::default() }),
			https_port: Some(443),
			..Config::default()
		}
	}

	#[test]
	fn reads_the_leaf_after_the_key() {
		let info = CertInfo::from_pem(&bundle(90)).expect("parsed");
		assert!(info.issuer.contains("Test CA"));
		assert_eq!(info.not_before.to_rfc3339(), "2020-01-01T00:00:00+00:00");
		assert_eq!((info.not_after - info.not_before).num_days(), 90);
		assert_eq!((info.renews_at() - info.not_before).num_days(), 60);
		assert!(CertInfo::from_pem(b"not a pem").is_none());
	}

	#[test]
	fn state_follows_orders_and_errors() {
		let status = HttpsStatus::new(&acme_config());
		assert_eq!(status.view().state, Some(CertState::Pending));
		assert!(status.failed("connection refused".into()));
		assert!(!status.failed("connection refused again".into()));
		assert_eq!(status.view().state, Some(CertState::Failed));
		status.observe(&bundle(90));
		status.deployed();
		let view = status.view();
		assert_eq!(view.state, Some(CertState::Expired));
		assert_eq!(view.last_error, None);
		assert_eq!(view.domains, ["panel.example.com"]);
		assert_eq!(view.mode, HttpsMode::Acme);
	}

	#[test]
	fn off_and_hosted_panels_report_no_certificate() {
		let off = HttpsStatus::new(&Config::default()).view();
		assert_eq!((off.mode, off.state), (HttpsMode::Off, None));
		let hosted = Config { hosted_domain: Some("obsidian.example".into()), ..Config::default() };
		assert_eq!(HttpsStatus::new(&hosted).view().mode, HttpsMode::Hosted);
	}
}
