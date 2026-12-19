use std::fmt;
use std::sync::Arc;

use arc_swap::ArcSwapOption;
use rustls::ServerConfig;
use rustls::crypto::CryptoProvider;
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};

#[derive(Debug, thiserror::Error)]
pub enum TlsError {
	#[error("the certificate PEM has no certificate")]
	NoCertificate,
	#[error("the certificate PEM could not be read: {0}")]
	Certificate(rustls_pki_types::pem::Error),
	#[error("the private key PEM could not be read: {0}")]
	Key(rustls_pki_types::pem::Error),
	#[error(transparent)]
	Rustls(#[from] rustls::Error),
}

/// The provider every TLS object here is built with. The workspace compiles both of rustls'
/// providers, so relying on the process default would panic.
pub fn crypto_provider() -> Arc<CryptoProvider> {
	Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// Parses a full chain (leaf first) and its private key, and checks that they belong together.
pub fn certified_key_from_pem(cert_pem: &[u8], key_pem: &[u8]) -> Result<CertifiedKey, TlsError> {
	let chain = CertificateDer::pem_slice_iter(cert_pem).collect::<Result<Vec<_>, _>>().map_err(TlsError::Certificate)?;
	if chain.is_empty() {
		return Err(TlsError::NoCertificate);
	}
	let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(TlsError::Key)?;
	Ok(CertifiedKey::from_der(chain, key, &crypto_provider())?)
}

/// The certificate the HTTPS proxy presents. Renewals call [`CertResolver::set`]; handshakes
/// already running keep the certificate they started with. With no certificate set, every
/// handshake fails.
#[derive(Clone, Default)]
pub struct CertResolver(Arc<ArcSwapOption<CertifiedKey>>);

impl CertResolver {
	pub fn set(&self, key: CertifiedKey) {
		self.0.store(Some(Arc::new(key)));
	}

	pub fn clear(&self) {
		self.0.store(None);
	}

	pub fn current(&self) -> Option<Arc<CertifiedKey>> {
		self.0.load_full()
	}
}

impl ResolvesServerCert for CertResolver {
	fn resolve(&self, _client_hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
		self.0.load_full()
	}
}

impl fmt::Debug for CertResolver {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("CertResolver").field("loaded", &self.0.load().is_some()).finish()
	}
}

pub(crate) fn server_config(certs: CertResolver) -> Result<ServerConfig, TlsError> {
	let mut config = ServerConfig::builder_with_provider(crypto_provider())
		.with_safe_default_protocol_versions()?
		.with_no_client_auth()
		.with_cert_resolver(Arc::new(certs));
	config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
	Ok(config)
}
