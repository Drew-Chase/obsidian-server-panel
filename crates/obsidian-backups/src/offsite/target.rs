use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use obsidian_common::{CommonError, Result};
use tokio::sync::OnceCell;

use super::bucket::S3Bucket;
use super::config::OffsiteConfig;
use super::layout::Layout;
use super::model::{OffsiteCheck, OffsiteState};
use super::objects::Objects;
use super::vault::{Header, Vault};
use crate::manifest::Manifest;
use crate::store::blocking;

/// A bucket that was reached and unlocked.
pub(crate) struct Target {
	pub objects: Arc<dyn Objects>,
	pub vault: Vault,
	pub layout: Layout,
}

impl Target {
	pub async fn manifest(&self, folder: &str, id: &str) -> Result<Manifest> {
		let sealed = self
			.objects
			.get(&self.layout.snapshot(folder, id))
			.await?
			.ok_or_else(|| CommonError::NotFound(format!("off-site snapshot {id}")))?;
		let packed = self.vault.open(manifest_context(folder, id).as_bytes(), &sealed)?;
		let raw = zstd::stream::decode_all(packed.as_slice())?;
		let manifest: Manifest = serde_json::from_slice(&raw)?;
		if manifest.id != id {
			return Err(CommonError::Other(format!("the off-site index of snapshot {id} belongs to another snapshot")));
		}
		Ok(manifest)
	}

	pub async fn put_manifest(&self, folder: &str, manifest: &Manifest) -> Result<()> {
		let raw = serde_json::to_vec(manifest)?;
		let packed = zstd::stream::encode_all(raw.as_slice(), 3)?;
		let sealed = self.vault.seal(manifest_context(folder, &manifest.id).as_bytes(), &packed)?;
		self.objects.put(&self.layout.snapshot(folder, &manifest.id), sealed).await
	}

	pub async fn snapshot_ids(&self, folder: &str) -> Result<Vec<String>> {
		let prefix = self.layout.snapshots(folder);
		let keys = self.objects.list(&prefix).await?;
		Ok(super::layout::names(&keys, &prefix).filter(|id| crate::manifest::check_id(id).is_ok()).map(str::to_owned).collect())
	}

	pub async fn chunk_names(&self, folder: &str) -> Result<Vec<String>> {
		let prefix = self.layout.chunks(folder);
		let keys = self.objects.list(&prefix).await?;
		Ok(super::layout::names(&keys, &prefix).map(str::to_owned).collect())
	}
}

fn manifest_context(folder: &str, id: &str) -> String {
	format!("snapshot:{folder}/{id}")
}

/// The configured target. It connects on first use, so a bucket that is down never keeps the panel from starting.
pub(crate) struct Offsite {
	pub config: OffsiteConfig,
	objects: Arc<dyn Objects>,
	target: OnceCell<Arc<Target>>,
	error: Mutex<Option<String>>,
}

impl Offsite {
	pub fn new(config: OffsiteConfig) -> Result<Self> {
		let objects = Arc::new(S3Bucket::new(&config)?);
		Ok(Self::with_objects(config, objects))
	}

	pub fn with_objects(config: OffsiteConfig, objects: Arc<dyn Objects>) -> Self {
		Self { config, objects, target: OnceCell::new(), error: Mutex::default() }
	}

	pub async fn target(&self) -> Result<Arc<Target>> {
		let outcome = self.target.get_or_try_init(|| async { self.connect().await.map(Arc::new) }).await;
		let mut error = self.error.lock().unwrap_or_else(PoisonError::into_inner);
		match outcome {
			Ok(target) => {
				*error = None;
				Ok(Arc::clone(target))
			}
			Err(failure) => {
				*error = Some(failure.to_string());
				Err(failure)
			}
		}
	}

	pub fn state(&self) -> OffsiteState {
		OffsiteState {
			configured: true,
			connected: self.target.initialized(),
			error: self.error.lock().unwrap_or_else(PoisonError::into_inner).clone(),
		}
	}

	async fn header(&self, layout: &Layout) -> Result<Option<Header>> {
		match self.objects.get(&layout.header()).await? {
			Some(bytes) => serde_json::from_slice(&bytes)
				.map(Some)
				.map_err(|_| CommonError::Other("the encryption header in the bucket is damaged".into())),
			None => Ok(None),
		}
	}

	async fn connect(&self) -> Result<Target> {
		let layout = Layout::new(&self.config.prefix);
		let header = self.header(&layout).await?;
		let passphrase = self.config.passphrase.clone();
		let (vault, created) = blocking(move || match header {
			Some(header) => Vault::unlock(&header, &passphrase).map(|vault| (vault, None)),
			None => Vault::create(&passphrase).map(|(header, vault)| (vault, Some(header))),
		})
		.await?;
		if let Some(header) = created {
			self.objects.put(&layout.header(), serde_json::to_vec_pretty(&header)?).await?;
		}
		Ok(Target { objects: Arc::clone(&self.objects), vault, layout })
	}

	/// Writes, reads back and deletes a test object, then checks the passphrase against backups already there. Nothing
	/// else is written, so testing a passphrase does not claim the bucket for it.
	pub async fn check(&self) -> Result<OffsiteCheck> {
		let started = Instant::now();
		let layout = Layout::new(&self.config.prefix);
		let probe = layout.probe();
		let payload = rand::random::<[u8; 32]>().to_vec();
		self.objects.put(&probe, payload.clone()).await?;
		let read = self.objects.get(&probe).await?;
		self.objects.delete(&probe).await?;
		if read.as_deref() != Some(payload.as_slice()) {
			return Err(CommonError::Unavailable("the bucket did not return the test object that was just written".into()));
		}
		let round_trip_ms = started.elapsed().as_millis() as u64;
		let existing = match self.header(&layout).await? {
			Some(header) => {
				let passphrase = self.config.passphrase.clone();
				blocking(move || Vault::unlock(&header, &passphrase).map(drop)).await?;
				true
			}
			None => false,
		};
		Ok(OffsiteCheck { existing, round_trip_ms })
	}
}
