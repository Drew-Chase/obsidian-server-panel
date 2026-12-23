use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use color_eyre::Result;
use color_eyre::eyre::eyre;
use semver::Version;
use tokio::sync::Mutex;

use super::releases::{self, Fetched, Release};

const RETRY_AFTER: Duration = Duration::from_secs(5 * 60);

pub struct Snapshot {
	/// Newest version first.
	pub releases: Arc<[Release]>,
	pub checked_at: DateTime<Utc>,
	etag: Option<String>,
	read: Instant,
}

impl Snapshot {
	pub fn latest(&self) -> Option<&Release> {
		self.releases.first()
	}

	pub fn update_available(&self) -> bool {
		self.latest().is_some_and(|release| release.newer)
	}

	fn age(&self) -> Duration {
		self.read.elapsed()
	}
}

struct Failure {
	at: Instant,
	reason: String,
}

/// The release list, kept between checks so no request waits on GitHub while a recent list exists.
pub struct Feed {
	client: reqwest::Client,
	url: String,
	current: Version,
	cache: RwLock<Option<Arc<Snapshot>>>,
	/// Held while a check runs, and remembers the last failed one.
	checking: Mutex<Option<Failure>>,
}

impl Feed {
	pub fn new(client: reqwest::Client, url: impl Into<String>, current: Version) -> Self {
		Self { client, url: url.into(), current, cache: RwLock::new(None), checking: Mutex::new(None) }
	}

	pub fn current_version(&self) -> &Version {
		&self.current
	}

	pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
		self.cache.read().unwrap_or_else(PoisonError::into_inner).clone()
	}

	/// The list when it is younger than `max_age`, else a new one. A failed check answers with the last good list,
	/// and GitHub is not asked again for five minutes.
	pub async fn current(&self, max_age: Duration) -> Result<Arc<Snapshot>> {
		let fresh = |snapshot: &Arc<Snapshot>| snapshot.age() < max_age;
		if let Some(snapshot) = self.snapshot().filter(fresh) {
			return Ok(snapshot);
		}
		let mut failure = self.checking.lock().await;
		let cached = self.snapshot();
		if let Some(snapshot) = cached.clone().filter(fresh) {
			return Ok(snapshot);
		}
		if let Some(recent) = failure.as_ref().filter(|failure| failure.at.elapsed() < RETRY_AFTER) {
			return cached.ok_or_else(|| eyre!("{}", recent.reason));
		}
		match self.check(&mut failure).await {
			Ok(snapshot) => Ok(snapshot),
			Err(error) => cached.ok_or(error),
		}
	}

	/// Asks GitHub now, unless the list is younger than `floor`.
	pub async fn refresh(&self, floor: Duration) -> Result<Arc<Snapshot>> {
		let mut failure = self.checking.lock().await;
		if let Some(snapshot) = self.snapshot().filter(|snapshot| snapshot.age() < floor) {
			return Ok(snapshot);
		}
		self.check(&mut failure).await
	}

	async fn check(&self, failure: &mut Option<Failure>) -> Result<Arc<Snapshot>> {
		let previous = self.snapshot();
		let etag = previous.as_ref().and_then(|snapshot| snapshot.etag.as_deref());
		let fetched = match releases::fetch(&self.client, &self.url, etag, &self.current).await {
			Ok(fetched) => fetched,
			Err(error) => {
				*failure = Some(Failure { at: Instant::now(), reason: format!("{error:#}") });
				return Err(error);
			}
		};
		*failure = None;
		let (releases, etag) = match (fetched, previous) {
			(Fetched::Changed { releases, etag }, _) => (releases.into(), etag),
			(Fetched::Unchanged, Some(previous)) => (Arc::clone(&previous.releases), previous.etag.clone()),
			(Fetched::Unchanged, None) => (Arc::default(), None),
		};
		let snapshot = Arc::new(Snapshot { releases, etag, checked_at: Utc::now(), read: Instant::now() });
		*self.cache.write().unwrap_or_else(PoisonError::into_inner) = Some(Arc::clone(&snapshot));
		Ok(snapshot)
	}
}
