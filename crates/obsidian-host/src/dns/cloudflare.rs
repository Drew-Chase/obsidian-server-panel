use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use backon::{ExponentialBuilder, Retryable};
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::{DnsError, DnsProvider, DnsRecord, MANAGED_COMMENT, RecordSpec, RecordType, ZoneRecords};

const PAGE_SIZE: usize = 500;
const RATE_WINDOW: Duration = Duration::from_secs(300);
const MAX_BURST: u32 = 50;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const RETRIES: usize = 4;

/// A small client for Cloudflare's DNS records API, limited to `requests_per_5min` and retrying
/// rate limits and server errors.
pub struct Cloudflare {
	http: reqwest::Client,
	base: String,
	zone: String,
	token: String,
	ttl: u32,
	limiter: DefaultDirectRateLimiter,
	retry_delay: Duration,
}

#[derive(Deserialize)]
struct Envelope<T> {
	#[serde(default)]
	success: bool,
	#[serde(default)]
	errors: Vec<ApiMessage>,
	result: Option<T>,
	result_info: Option<ResultInfo>,
}

#[derive(Deserialize)]
struct ApiMessage {
	#[serde(default)]
	code: i64,
	#[serde(default)]
	message: String,
}

#[derive(Deserialize)]
struct ResultInfo {
	#[serde(default)]
	total_pages: usize,
	#[serde(default)]
	total_count: usize,
}

#[derive(Deserialize)]
struct ApiRecord {
	id: String,
	#[serde(rename = "type")]
	kind: RecordType,
	name: String,
	content: String,
	#[serde(default)]
	comment: Option<String>,
}

#[derive(Serialize)]
struct RecordBody<'a> {
	#[serde(rename = "type")]
	kind: RecordType,
	name: &'a str,
	content: &'a str,
	ttl: u32,
	proxied: bool,
	comment: &'a str,
}

impl From<ApiRecord> for DnsRecord {
	fn from(record: ApiRecord) -> Self {
		Self {
			id: record.id,
			kind: record.kind,
			name: record.name.to_ascii_lowercase(),
			content: record.content,
			managed: record.comment.as_deref() == Some(MANAGED_COMMENT),
		}
	}
}

impl Cloudflare {
	pub fn new(base: &str, zone: &str, token: &str, ttl: u32, requests_per_5min: u32) -> Result<Self, DnsError> {
		let per_window = NonZeroU32::new(requests_per_5min.max(1)).unwrap_or(NonZeroU32::MIN);
		let burst = NonZeroU32::new((per_window.get() / 20).clamp(1, MAX_BURST)).unwrap_or(NonZeroU32::MIN);
		let quota = Quota::with_period(RATE_WINDOW / per_window.get()).unwrap_or_else(|| Quota::per_second(NonZeroU32::MIN)).allow_burst(burst);
		Ok(Self {
			http: reqwest::Client::builder().timeout(REQUEST_TIMEOUT).user_agent(concat!("obsidian-host/", env!("CARGO_PKG_VERSION"))).build()?,
			base: base.trim_end_matches('/').to_owned(),
			zone: zone.to_owned(),
			token: token.to_owned(),
			ttl: ttl.max(1),
			limiter: RateLimiter::direct(quota),
			retry_delay: Duration::from_secs(1),
		})
	}

	/// The first back-off after a rate limit or server error. It doubles on each retry.
	pub fn with_retry_delay(mut self, delay: Duration) -> Self {
		self.retry_delay = delay;
		self
	}

	fn records_url(&self) -> String {
		format!("{}/zones/{}/dns_records", self.base, self.zone)
	}

	async fn call<T: DeserializeOwned>(&self, build: impl Fn() -> RequestBuilder) -> Result<Envelope<T>, DnsError> {
		let attempt = || async {
			self.limiter.until_ready().await;
			let response = build().bearer_auth(&self.token).send().await?;
			let status = response.status();
			let body = response.bytes().await?;
			let envelope: Option<Envelope<T>> = serde_json::from_slice(&body).ok();
			match envelope {
				Some(envelope) if status.is_success() && envelope.success => Ok(envelope),
				Some(envelope) => Err(api_error(status, &envelope.errors)),
				None => Err(DnsError::Api { status: status.as_u16(), message: String::from_utf8_lossy(&body).chars().take(200).collect() }),
			}
		};
		attempt
			.retry(ExponentialBuilder::default().with_min_delay(self.retry_delay).with_max_delay(Duration::from_secs(60)).with_max_times(RETRIES))
			.when(DnsError::retryable)
			.notify(|error, delay| tracing::debug!(%error, ?delay, "retrying a Cloudflare request"))
			.await
	}

	fn body<'a>(&self, record: &'a RecordSpec) -> RecordBody<'a> {
		RecordBody { kind: record.kind, name: &record.name, content: &record.content, ttl: self.ttl, proxied: false, comment: MANAGED_COMMENT }
	}
}

fn api_error(status: StatusCode, errors: &[ApiMessage]) -> DnsError {
	let message = if errors.is_empty() {
		status.canonical_reason().unwrap_or("request failed").to_owned()
	} else {
		errors.iter().map(|error| format!("{} ({})", error.message, error.code)).collect::<Vec<_>>().join("; ")
	};
	DnsError::Api { status: status.as_u16(), message }
}

#[async_trait]
impl DnsProvider for Cloudflare {
	async fn list(&self) -> Result<ZoneRecords, DnsError> {
		let mut zone = ZoneRecords::default();
		let mut page = 1;
		loop {
			let envelope: Envelope<Vec<ApiRecord>> =
				self.call(|| self.http.get(self.records_url()).query(&[("per_page", PAGE_SIZE), ("page", page)])).await?;
			let info = envelope.result_info;
			zone.records.extend(envelope.result.unwrap_or_default().into_iter().map(DnsRecord::from));
			let (pages, total) = info.map_or((page, zone.records.len()), |info| (info.total_pages, info.total_count));
			zone.total = total.max(zone.records.len());
			if page >= pages {
				return Ok(zone);
			}
			page += 1;
		}
	}

	async fn create(&self, record: &RecordSpec) -> Result<DnsRecord, DnsError> {
		let body = self.body(record);
		let envelope: Envelope<ApiRecord> = self.call(|| self.http.post(self.records_url()).json(&body)).await?;
		created(envelope)
	}

	async fn update(&self, id: &str, record: &RecordSpec) -> Result<DnsRecord, DnsError> {
		let body = self.body(record);
		let url = format!("{}/{id}", self.records_url());
		let envelope: Envelope<ApiRecord> = self.call(|| self.http.request(Method::PUT, &url).json(&body)).await?;
		created(envelope)
	}

	async fn delete(&self, id: &str) -> Result<(), DnsError> {
		let url = format!("{}/{id}", self.records_url());
		match self.call::<serde_json::Value>(|| self.http.delete(&url)).await {
			Ok(_) => Ok(()),
			Err(DnsError::Api { status: 404, .. }) => Ok(()),
			Err(error) => Err(error),
		}
	}
}

fn created(envelope: Envelope<ApiRecord>) -> Result<DnsRecord, DnsError> {
	envelope.result.map(DnsRecord::from).ok_or_else(|| DnsError::Api { status: 200, message: "the answer held no record".to_owned() })
}

#[cfg(test)]
#[path = "cloudflare_tests.rs"]
mod tests;
