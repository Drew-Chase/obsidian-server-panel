use async_trait::async_trait;
use obsidian_common::Result;

/// The few object operations off-site backups need, so the logic above them does not depend on S3.
#[async_trait]
pub(crate) trait Objects: Send + Sync {
	async fn put(&self, key: &str, body: Vec<u8>) -> Result<()>;
	/// `None` when there is no object at `key`.
	async fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
	/// Succeeds when there is nothing at `key`.
	async fn delete(&self, key: &str) -> Result<()>;
	async fn list(&self, prefix: &str) -> Result<Vec<String>>;
}

#[cfg(test)]
pub(crate) mod memory {
	use std::collections::BTreeMap;
	use std::sync::Mutex;
	use std::sync::atomic::{AtomicUsize, Ordering};

	use super::*;

	#[derive(Default)]
	pub(crate) struct MemoryObjects {
		objects: Mutex<BTreeMap<String, Vec<u8>>>,
		pub puts: AtomicUsize,
	}

	impl MemoryObjects {
		pub fn keys(&self) -> Vec<String> {
			self.objects.lock().unwrap().keys().cloned().collect()
		}

		pub fn puts(&self) -> usize {
			self.puts.load(Ordering::SeqCst)
		}

		pub fn corrupt(&self, key: &str) {
			if let Some(body) = self.objects.lock().unwrap().get_mut(key) {
				let last = body.len() - 1;
				body[last] ^= 0xff;
			}
		}
	}

	#[async_trait]
	impl Objects for MemoryObjects {
		async fn put(&self, key: &str, body: Vec<u8>) -> Result<()> {
			self.puts.fetch_add(1, Ordering::SeqCst);
			self.objects.lock().unwrap().insert(key.to_owned(), body);
			Ok(())
		}

		async fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
			Ok(self.objects.lock().unwrap().get(key).cloned())
		}

		async fn delete(&self, key: &str) -> Result<()> {
			self.objects.lock().unwrap().remove(key);
			Ok(())
		}

		async fn list(&self, prefix: &str) -> Result<Vec<String>> {
			Ok(self.objects.lock().unwrap().keys().filter(|key| key.starts_with(prefix)).cloned().collect())
		}
	}
}
