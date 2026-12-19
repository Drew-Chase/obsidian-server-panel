use std::io;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use rustls_acme::caches::DirCache;
use rustls_acme::{AccountCache, CertCache};

use super::status::HttpsStatus;

/// Keeps the account key and certificates on disk and tells the status which certificate is being served.
pub struct ObservedCache {
	inner: DirCache<PathBuf>,
	status: HttpsStatus,
}

impl ObservedCache {
	pub fn new(dir: PathBuf, status: HttpsStatus) -> Self {
		Self { inner: DirCache::new(dir), status }
	}
}

/// The folder holds private keys, so only the panel's own user may enter it.
pub fn prepare(dir: &Path) -> io::Result<()> {
	std::fs::create_dir_all(dir)?;
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
	}
	Ok(())
}

#[async_trait]
impl CertCache for ObservedCache {
	type EC = io::Error;

	async fn load_cert(&self, domains: &[String], directory_url: &str) -> Result<Option<Vec<u8>>, io::Error> {
		let bundle = self.inner.load_cert(domains, directory_url).await?;
		if let Some(bundle) = &bundle {
			self.status.observe(bundle);
		}
		Ok(bundle)
	}

	/// A new certificate is served even when it can't be stored, so the status follows it first.
	async fn store_cert(&self, domains: &[String], directory_url: &str, cert: &[u8]) -> Result<(), io::Error> {
		self.status.observe(cert);
		self.inner.store_cert(domains, directory_url, cert).await
	}
}

#[async_trait]
impl AccountCache for ObservedCache {
	type EA = io::Error;

	async fn load_account(&self, contact: &[String], directory_url: &str) -> Result<Option<Vec<u8>>, io::Error> {
		self.inner.load_account(contact, directory_url).await
	}

	async fn store_account(&self, contact: &[String], directory_url: &str, account: &[u8]) -> Result<(), io::Error> {
		self.inner.store_account(contact, directory_url, account).await
	}
}
