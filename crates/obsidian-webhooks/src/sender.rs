use std::error::Error as _;
use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use governor::{DefaultKeyedRateLimiter, Quota};
use obsidian_common::{CommonError, Result};
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, StatusCode, Url, redirect};
use serde_json::Value;

use crate::guard::{Blocked, PublicOnly, literal_is_public};

const TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_ATTEMPTS: u32 = 3;
const BACKOFF: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(10)];
const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
/// Discord allows 30 messages a minute per webhook, the strictest of the services.
const PER_MINUTE: u32 = 30;
const MAX_ERROR_CHARS: usize = 300;
const MAX_BODY_BYTES: usize = 2048;

#[derive(Debug, Clone, Default)]
pub struct Outcome {
	pub ok: bool,
	pub status_code: Option<u16>,
	pub error: Option<String>,
	pub attempts: u32,
	pub duration_ms: u64,
}

pub struct Sender {
	public: Client,
	open: Client,
	limiter: DefaultKeyedRateLimiter<i64>,
}

impl Sender {
	pub fn new() -> Result<Self> {
		let build = |public: bool| {
			let builder = Client::builder()
				.user_agent(concat!("Obsidian-Server-Panel/", env!("CARGO_PKG_VERSION")))
				.timeout(TIMEOUT)
				.connect_timeout(CONNECT_TIMEOUT)
				.redirect(redirect::Policy::none());
			let builder = if public { builder.no_proxy().dns_resolver(PublicOnly) } else { builder };
			builder.build().map_err(|error| CommonError::Other(format!("could not set up the webhook client: {error}")))
		};
		let quota = Quota::per_minute(NonZeroU32::new(PER_MINUTE).unwrap_or(NonZeroU32::MIN));
		Ok(Self { public: build(true)?, open: build(false)?, limiter: DefaultKeyedRateLimiter::keyed(quota) })
	}

	pub async fn wait_turn(&self, webhook: i64) {
		self.limiter.until_key_ready(&webhook).await;
	}

	pub fn try_turn(&self, webhook: i64) -> bool {
		self.limiter.check_key(&webhook).is_ok()
	}

	pub async fn send(&self, url: &Url, allow_private: bool, body: &Value) -> Outcome {
		let started = Instant::now();
		if !allow_private && !literal_is_public(url) {
			return Outcome {
				error: Some("the address is on a private network; only administrators can send webhooks there".into()),
				attempts: 0,
				..Outcome::default()
			};
		}
		let client = if allow_private { &self.open } else { &self.public };
		let mut outcome = Outcome::default();
		for attempt in 1..=MAX_ATTEMPTS {
			outcome.attempts = attempt;
			let wait = match client.post(url.clone()).json(body).send().await {
				Ok(response) => {
					let status = response.status();
					outcome.status_code = Some(status.as_u16());
					if status.is_success() {
						outcome.ok = true;
						outcome.error = None;
						break;
					}
					let retry_after = retry_after(&response);
					outcome.error = Some(describe_status(status, &snippet(response).await));
					if !retryable(status) {
						break;
					}
					retry_after
				}
				Err(error) => {
					outcome.status_code = None;
					let builder = error.is_builder() || is_blocked(&error);
					outcome.error = Some(describe_error(error));
					if builder {
						break;
					}
					None
				}
			};
			if attempt == MAX_ATTEMPTS {
				break;
			}
			let backoff = BACKOFF[(attempt as usize - 1).min(BACKOFF.len() - 1)];
			tokio::time::sleep(wait.map_or(backoff, |wait| wait.min(MAX_RETRY_AFTER))).await;
		}
		outcome.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
		outcome
	}
}

fn retryable(status: StatusCode) -> bool {
	status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error()
}

fn retry_after(response: &reqwest::Response) -> Option<Duration> {
	let seconds: f64 = response.headers().get(RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()?;
	(seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

fn describe_status(status: StatusCode, body: &str) -> String {
	let body = body.trim();
	let reason = status.canonical_reason().unwrap_or("error");
	let text = if body.is_empty() { format!("{} {reason}", status.as_u16()) } else { format!("{} {reason}: {body}", status.as_u16()) };
	clip(&text)
}

/// Walks the cause chain, because the outer message only says the request failed. The URL is dropped, since it holds the token.
fn describe_error(error: reqwest::Error) -> String {
	let error = error.without_url();
	let mut parts = Vec::new();
	if error.is_timeout() {
		parts.push("the request timed out".to_owned());
	}
	let mut source = error.source();
	while let Some(cause) = source {
		let text = cause.to_string();
		if !parts.iter().any(|part: &String| part.contains(&text)) {
			parts.push(text);
		}
		source = cause.source();
	}
	if parts.is_empty() {
		parts.push(error.to_string());
	}
	clip(&parts.join(": "))
}

fn clip(text: &str) -> String {
	match text.char_indices().nth(MAX_ERROR_CHARS) {
		Some((cut, _)) => format!("{}…", &text[..cut]),
		None => text.to_owned(),
	}
}

/// Reads only the start of an error body, which is all a message needs, so a hostile endpoint cannot make the panel buffer a large reply.
async fn snippet(mut response: reqwest::Response) -> String {
	let mut bytes = Vec::new();
	while bytes.len() < MAX_BODY_BYTES {
		match response.chunk().await {
			Ok(Some(chunk)) => bytes.extend_from_slice(&chunk),
			_ => break,
		}
	}
	bytes.truncate(MAX_BODY_BYTES);
	String::from_utf8_lossy(&bytes).into_owned()
}

fn is_blocked(error: &reqwest::Error) -> bool {
	let mut source = error.source();
	while let Some(cause) = source {
		if cause.is::<Blocked>() {
			return true;
		}
		source = cause.source();
	}
	false
}
