use std::num::NonZeroU32;
use std::time::Duration;

use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use moka::future::Cache;
use obsidian_common::{CommonError, Result};
use reqwest::StatusCode;
use serde::Deserialize;

const PROFILE_URL: &str = "https://api.minecraftservices.com/minecraft/profile/lookup/name";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
const FOUND_TTL: Duration = Duration::from_secs(60 * 60);
const MISSING_TTL: Duration = Duration::from_secs(5 * 60);
const CACHE_CAPACITY: u64 = 2048;
const LOOKUPS_PER_MINUTE: u32 = 30;
const LOOKUP_BURST: u32 = 10;
const MAX_PROFILE_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
	pub uuid: String,
	pub name: String,
}

#[derive(Deserialize)]
struct Reply {
	id: String,
	name: String,
}

pub struct Mojang {
	http: reqwest::Client,
	base: String,
	found: Cache<String, Profile>,
	missing: Cache<String, ()>,
	limiter: DefaultDirectRateLimiter,
}

impl Default for Mojang {
	fn default() -> Self {
		Self::with_base(PROFILE_URL)
	}
}

impl Mojang {
	pub(crate) fn with_base(base: &str) -> Self {
		let quota = Quota::per_minute(NonZeroU32::new(LOOKUPS_PER_MINUTE).expect("quota is not zero"))
			.allow_burst(NonZeroU32::new(LOOKUP_BURST).expect("burst is not zero"));
		Self {
			http: reqwest::Client::builder().timeout(REQUEST_TIMEOUT).build().unwrap_or_default(),
			base: base.trim_end_matches('/').to_owned(),
			found: Cache::builder().max_capacity(CACHE_CAPACITY).time_to_live(FOUND_TTL).build(),
			missing: Cache::builder().max_capacity(CACHE_CAPACITY).time_to_live(MISSING_TTL).build(),
			limiter: RateLimiter::direct(quota),
		}
	}

	pub async fn lookup(&self, name: &str) -> Result<Profile> {
		if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_') {
			return Err(unknown(name));
		}
		let key = name.to_ascii_lowercase();
		if let Some(profile) = self.found.get(&key).await {
			return Ok(profile);
		}
		if self.missing.contains_key(&key) {
			return Err(unknown(name));
		}
		if self.limiter.check().is_err() {
			return Err(CommonError::Conflict("too many Mojang lookups, wait a moment and try again".into()));
		}
		let response = self
			.http
			.get(format!("{}/{name}", self.base))
			.send()
			.await
			.map_err(|error| unavailable(&error.to_string()))?;
		match response.status() {
			StatusCode::OK => {}
			StatusCode::NOT_FOUND | StatusCode::NO_CONTENT | StatusCode::BAD_REQUEST => {
				self.missing.insert(key, ()).await;
				return Err(unknown(name));
			}
			StatusCode::TOO_MANY_REQUESTS => {
				return Err(CommonError::Conflict("Mojang is rate limiting lookups, wait a minute and try again".into()));
			}
			status => return Err(unavailable(&format!("HTTP {status}"))),
		}
		let body = response.bytes().await.map_err(|error| unavailable(&error.to_string()))?;
		if body.len() > MAX_PROFILE_BYTES {
			return Err(unavailable("the reply is too large"));
		}
		let reply: Reply = serde_json::from_slice(&body).map_err(|error| unavailable(&error.to_string()))?;
		let profile = Profile { uuid: dashed(&reply.id)?, name: reply.name };
		self.found.insert(key, profile.clone()).await;
		Ok(profile)
	}
}

fn unknown(name: &str) -> CommonError {
	CommonError::NotFound(format!("{name} is not a Minecraft account"))
}

fn unavailable(detail: &str) -> CommonError {
	CommonError::Conflict(format!("Mojang could not be reached to look the player up ({detail})"))
}

fn dashed(id: &str) -> Result<String> {
	let hex = id.replace('-', "").to_ascii_lowercase();
	if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
		return Err(unavailable("the reply had no valid UUID"));
	}
	Ok(format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]))
}

#[cfg(test)]
mod tests {
	use std::sync::Arc;
	use std::sync::atomic::{AtomicUsize, Ordering};

	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::TcpListener;

	use super::*;

	async fn serve(status: &'static str, body: &'static str) -> (String, Arc<AtomicUsize>) {
		let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
		let base = format!("http://{}", listener.local_addr().unwrap());
		let hits = Arc::new(AtomicUsize::new(0));
		let counter = hits.clone();
		tokio::spawn(async move {
			loop {
				let Ok((mut stream, _)) = listener.accept().await else { return };
				counter.fetch_add(1, Ordering::SeqCst);
				let mut buffer = [0u8; 1024];
				let _ = stream.read(&mut buffer).await;
				let reply =
					format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
				let _ = stream.write_all(reply.as_bytes()).await;
			}
		});
		(base, hits)
	}

	#[tokio::test]
	async fn finds_a_profile_and_caches_it() {
		let (base, hits) = serve("200 OK", r#"{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch"}"#).await;
		let mojang = Mojang::with_base(&base);
		let profile = mojang.lookup("notch").await.unwrap();
		assert_eq!(profile.uuid, "069a79f4-44e9-4726-a5be-fca90e38aaf5");
		assert_eq!(profile.name, "Notch");
		mojang.lookup("NOTCH").await.unwrap();
		assert_eq!(hits.load(Ordering::SeqCst), 1);
	}

	#[tokio::test]
	async fn remembers_unknown_names() {
		let (base, hits) = serve("404 Not Found", "{}").await;
		let mojang = Mojang::with_base(&base);
		assert!(matches!(mojang.lookup("nobody_here").await, Err(CommonError::NotFound(_))));
		assert!(matches!(mojang.lookup("nobody_here").await, Err(CommonError::NotFound(_))));
		assert_eq!(hits.load(Ordering::SeqCst), 1);
	}

	#[tokio::test]
	async fn reports_mojang_rate_limits_without_caching_them() {
		let (base, hits) = serve("429 Too Many Requests", "{}").await;
		let mojang = Mojang::with_base(&base);
		assert!(matches!(mojang.lookup("steve").await, Err(CommonError::Conflict(_))));
		assert!(matches!(mojang.lookup("steve").await, Err(CommonError::Conflict(_))));
		assert_eq!(hits.load(Ordering::SeqCst), 2);
	}

	#[tokio::test]
	async fn throttles_bursts_before_they_reach_mojang() {
		let (base, hits) = serve("404 Not Found", "{}").await;
		let mojang = Mojang::with_base(&base);
		for index in 0..LOOKUP_BURST + 3 {
			let _ = mojang.lookup(&format!("player{index}")).await;
		}
		assert_eq!(hits.load(Ordering::SeqCst), LOOKUP_BURST as usize);
	}

	#[test]
	fn rejects_malformed_uuids() {
		assert!(dashed("nothex").is_err());
		assert!(dashed("069a79f444e94726a5befca90e38aaf5").is_ok());
	}

	#[tokio::test]
	async fn never_sends_names_java_accounts_cannot_have() {
		let (base, hits) = serve("200 OK", r#"{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch"}"#).await;
		let mojang = Mojang::with_base(&base);
		assert!(matches!(mojang.lookup("..").await, Err(CommonError::NotFound(_))));
		assert!(matches!(mojang.lookup(".BedrockSteve").await, Err(CommonError::NotFound(_))));
		assert_eq!(hits.load(Ordering::SeqCst), 0);
	}
}
