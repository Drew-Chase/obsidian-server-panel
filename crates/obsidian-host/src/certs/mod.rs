//! The HTTPS proxy's certificate: stored under `{data_dir}/tls`, checked for expiry and names,
//! and hot-swapped into the router's [`CertResolver`] whenever it changes.

mod acme;
mod renew;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use obsidian_router::{CertResolver, TlsError, certified_key_from_pem};
use x509_parser::extensions::GeneralName;
use x509_parser::pem::Pem;

pub use self::acme::{AcmeClient, AcmeError};
pub use self::renew::{Renewal, spawn_renewal};

const CHAIN_FILE: &str = "fullchain.pem";
const KEY_FILE: &str = "privkey.pem";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertInfo {
	pub names: Vec<String>,
	/// Unix seconds.
	pub not_after: i64,
}

impl CertInfo {
	pub fn covers(&self, names: &[String]) -> bool {
		names.iter().all(|name| self.names.iter().any(|have| have.eq_ignore_ascii_case(name)))
	}

	pub fn expires_within(&self, now: i64, seconds: i64) -> bool {
		self.not_after - now <= seconds
	}
}

#[derive(Debug, thiserror::Error)]
pub enum CertError {
	#[error(transparent)]
	Io(#[from] std::io::Error),
	#[error(transparent)]
	Tls(#[from] TlsError),
	#[error("the certificate could not be read: {0}")]
	Parse(String),
	#[error(transparent)]
	Generate(#[from] rcgen::Error),
}

/// The certificate files and the resolver the HTTPS proxy reads.
#[derive(Debug, Clone)]
pub struct CertStore {
	dir: PathBuf,
	resolver: CertResolver,
}

impl CertStore {
	pub fn new(dir: PathBuf, resolver: CertResolver) -> Self {
		Self { dir, resolver }
	}

	pub fn dir(&self) -> &Path {
		&self.dir
	}

	pub fn resolver(&self) -> &CertResolver {
		&self.resolver
	}

	pub fn chain_path(&self) -> PathBuf {
		self.dir.join(CHAIN_FILE)
	}

	pub fn key_path(&self) -> PathBuf {
		self.dir.join(KEY_FILE)
	}

	/// Loads the stored certificate into the resolver. `None` when there is none or it is unusable.
	pub fn load(&self) -> Option<CertInfo> {
		let chain = std::fs::read(self.chain_path()).ok()?;
		let key = std::fs::read(self.key_path()).ok()?;
		match self.activate(&chain, &key) {
			Ok(info) => Some(info),
			Err(error) => {
				tracing::warn!(%error, dir = %self.dir.display(), "the stored certificate could not be used");
				None
			}
		}
	}

	/// Checks the pair, writes it to disk and swaps it in.
	pub fn install(&self, chain_pem: &str, key_pem: &str) -> Result<CertInfo, CertError> {
		let info = self.activate(chain_pem.as_bytes(), key_pem.as_bytes())?;
		std::fs::create_dir_all(&self.dir)?;
		write_atomic(&self.key_path(), key_pem.as_bytes(), true)?;
		write_atomic(&self.chain_path(), chain_pem.as_bytes(), false)?;
		Ok(info)
	}

	/// A throwaway certificate for local development. It is not written to disk.
	pub fn self_signed(&self, names: &[String]) -> Result<CertInfo, CertError> {
		let generated = rcgen::generate_simple_self_signed(names.to_vec())?;
		self.activate(generated.cert.pem().as_bytes(), generated.signing_key.serialize_pem().as_bytes())
	}

	fn activate(&self, chain_pem: &[u8], key_pem: &[u8]) -> Result<CertInfo, CertError> {
		let key = certified_key_from_pem(chain_pem, key_pem)?;
		let info = cert_info(chain_pem)?;
		self.resolver.set(key);
		Ok(info)
	}

	pub fn modified(&self) -> Option<SystemTime> {
		let chain = std::fs::metadata(self.chain_path()).and_then(|meta| meta.modified()).ok()?;
		let key = std::fs::metadata(self.key_path()).and_then(|meta| meta.modified()).ok()?;
		Some(chain.max(key))
	}
}

/// Reads the leaf certificate's DNS names and expiry.
pub fn cert_info(chain_pem: &[u8]) -> Result<CertInfo, CertError> {
	let (pem, _) = Pem::read(std::io::Cursor::new(chain_pem)).map_err(|error| CertError::Parse(error.to_string()))?;
	let leaf = pem.parse_x509().map_err(|error| CertError::Parse(error.to_string()))?;
	let names = leaf
		.subject_alternative_name()
		.map_err(|error| CertError::Parse(error.to_string()))?
		.map(|san| {
			san.value
				.general_names
				.iter()
				.filter_map(|name| match name {
					GeneralName::DNSName(dns) => Some((*dns).to_ascii_lowercase()),
					_ => None,
				})
				.collect()
		})
		.unwrap_or_default();
	Ok(CertInfo { names, not_after: leaf.validity().not_after.timestamp() })
}

fn write_atomic(path: &Path, contents: &[u8], private: bool) -> std::io::Result<()> {
	let tmp = path.with_extension("tmp");
	{
		let mut options = std::fs::OpenOptions::new();
		options.write(true).create(true).truncate(true);
		#[cfg(unix)]
		if private {
			use std::os::unix::fs::OpenOptionsExt;
			options.mode(0o600);
		}
		#[cfg(not(unix))]
		let _ = private;
		let mut file = options.open(&tmp)?;
		file.write_all(contents)?;
		file.sync_all()?;
	}
	std::fs::rename(&tmp, path)
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
