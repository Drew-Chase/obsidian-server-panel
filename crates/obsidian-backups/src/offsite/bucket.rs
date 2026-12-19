use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use backon::{ExponentialBuilder, Retryable};
use bytes::Bytes;
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use obsidian_common::{CommonError, Result};
use reqwest::{Method, StatusCode};
use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use url::Url;

use super::config::OffsiteConfig;
use super::objects::Objects;

const SIGNED_FOR: Duration = Duration::from_secs(60 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const RETRIES: usize = 4;
const THROTTLE_UNIT: u64 = 1024;

/// An S3-compatible bucket, reached with presigned requests so any provider that speaks Signature V4 works.
pub(crate) struct S3Bucket {
	http: reqwest::Client,
	bucket: Bucket,
	credentials: Credentials,
	limiter: Option<Throttle>,
}

struct Throttle {
	limiter: DefaultDirectRateLimiter,
	burst: NonZeroU32,
}

struct Failure {
	transient: bool,
	message: String,
}

impl S3Bucket {
	pub fn new(config: &OffsiteConfig) -> Result<Self> {
		let style = if config.path_style { UrlStyle::Path } else { UrlStyle::VirtualHost };
		let bucket = Bucket::new(config.endpoint_url()?, style, config.bucket.clone(), config.region.clone()).map_err(|error| {
			CommonError::Invalid(format!("the bucket cannot be reached through this endpoint ({error}); try path-style addressing"))
		})?;
		let http = reqwest::Client::builder()
			.user_agent(concat!("obsidian-server-panel/", env!("CARGO_PKG_VERSION")))
			.connect_timeout(CONNECT_TIMEOUT)
			.read_timeout(STALL_TIMEOUT)
			.build()
			.map_err(|error| CommonError::Other(format!("could not set up the storage client: {error}")))?;
		let limiter = config.bytes_per_second().map(|bytes| {
			let units = NonZeroU32::new((bytes / THROTTLE_UNIT).clamp(1, u64::from(u32::MAX)) as u32).unwrap_or(NonZeroU32::MIN);
			Throttle { limiter: RateLimiter::direct(Quota::per_second(units)), burst: units }
		});
		Ok(Self {
			http,
			bucket,
			credentials: Credentials::new(config.access_key_id.clone(), config.secret_access_key.clone()),
			limiter,
		})
	}

	async fn throttle(&self, bytes: usize) {
		let Some(throttle) = &self.limiter else {
			return;
		};
		let mut units = (bytes as u64).div_ceil(THROTTLE_UNIT);
		while units > 0 {
			let step = units.min(u64::from(throttle.burst.get()));
			let cells = NonZeroU32::new(step as u32).unwrap_or(NonZeroU32::MIN);
			if throttle.limiter.until_n_ready(cells).await.is_err() {
				return;
			}
			units -= step;
		}
	}

	async fn send(&self, method: Method, url: Url, body: Option<Bytes>) -> Result<Option<reqwest::Response>> {
		let is_put = method == Method::PUT;
		let attempt = || {
			let request = self.http.request(method.clone(), url.clone());
			let request = match &body {
				Some(body) => request.body(body.clone()),
				None => request,
			};
			async move {
				let response = request.send().await.map_err(|error| Failure {
					transient: true,
					message: format!("could not reach the storage server: {}", error.without_url()),
				})?;
				let status = response.status();
				if status.is_success() {
					return Ok(Some(response));
				}
				if status == StatusCode::NOT_FOUND && !is_put {
					let text = response.text().await.unwrap_or_default();
					if !text.contains("NoSuchBucket") {
						return Ok(None);
					}
					return Err(Failure { transient: false, message: describe(status, &text) });
				}
				let text = response.text().await.unwrap_or_default();
				let transient = status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS;
				Err(Failure { transient, message: describe(status, &text) })
			}
		};
		let policy = ExponentialBuilder::default().with_min_delay(Duration::from_millis(500)).with_max_times(RETRIES).with_jitter();
		attempt.retry(policy).when(|failure| failure.transient).await.map_err(|failure| CommonError::Unavailable(failure.message))
	}
}

#[async_trait]
impl Objects for S3Bucket {
	async fn put(&self, key: &str, body: Vec<u8>) -> Result<()> {
		self.throttle(body.len()).await;
		let url = self.bucket.put_object(Some(&self.credentials), key).sign(SIGNED_FOR);
		self.send(Method::PUT, url, Some(Bytes::from(body))).await?;
		Ok(())
	}

	async fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
		let url = self.bucket.get_object(Some(&self.credentials), key).sign(SIGNED_FOR);
		let Some(response) = self.send(Method::GET, url, None).await? else {
			return Ok(None);
		};
		let body = response
			.bytes()
			.await
			.map_err(|error| CommonError::Unavailable(format!("the download from the storage server broke off: {}", error.without_url())))?;
		self.throttle(body.len()).await;
		Ok(Some(body.to_vec()))
	}

	async fn delete(&self, key: &str) -> Result<()> {
		let url = self.bucket.delete_object(Some(&self.credentials), key).sign(SIGNED_FOR);
		self.send(Method::DELETE, url, None).await?;
		Ok(())
	}

	async fn list(&self, prefix: &str) -> Result<Vec<String>> {
		let mut keys = Vec::new();
		let mut token: Option<String> = None;
		loop {
			let url = {
				let mut action = self.bucket.list_objects_v2(Some(&self.credentials));
				action.with_prefix(prefix);
				if let Some(token) = &token {
					action.with_continuation_token(token.as_str());
				}
				action.sign(SIGNED_FOR)
			};
			let Some(response) = self.send(Method::GET, url, None).await? else {
				return Err(CommonError::Unavailable("the storage server says the bucket does not exist".into()));
			};
			let text = response
				.text()
				.await
				.map_err(|error| CommonError::Unavailable(format!("the bucket listing broke off: {}", error.without_url())))?;
			let page = ListObjectsV2::parse_response(&text)
				.map_err(|error| CommonError::Unavailable(format!("the storage server sent a listing that cannot be read: {error}")))?;
			keys.extend(page.contents.into_iter().map(|object| object.key));
			match page.next_continuation_token {
				Some(next) if !next.is_empty() => token = Some(next),
				_ => return Ok(keys),
			}
		}
	}
}

fn describe(status: StatusCode, body: &str) -> String {
	let field = |name: &str| {
		let (_, rest) = body.split_once(&format!("<{name}>"))?;
		let (value, _) = rest.split_once(&format!("</{name}>"))?;
		Some(value.trim()).filter(|value| !value.is_empty())
	};
	match (field("Code"), field("Message")) {
		(Some(code), Some(message)) => format!("the storage server answered {status}: {code}: {message}"),
		(Some(code), None) => format!("the storage server answered {status}: {code}"),
		_ => format!("the storage server answered {status}"),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn s3_errors_name_the_code_and_message() {
		let body = "<?xml version=\"1.0\"?><Error><Code>AccessDenied</Code><Message>Access Denied</Message></Error>";
		assert_eq!(describe(StatusCode::FORBIDDEN, body), "the storage server answered 403 Forbidden: AccessDenied: Access Denied");
		assert_eq!(describe(StatusCode::BAD_GATEWAY, "<html>"), "the storage server answered 502 Bad Gateway");
	}

	#[test]
	fn presigned_urls_follow_the_addressing_style() {
		let config = OffsiteConfig {
			endpoint: Some("http://127.0.0.1:9000".into()),
			bucket: "backups".into(),
			access_key_id: "key".into(),
			secret_access_key: "secret".into(),
			path_style: true,
			..OffsiteConfig::default()
		};
		let bucket = S3Bucket::new(&config).unwrap();
		let url = bucket.bucket.put_object(Some(&bucket.credentials), "obsidian/a").sign(SIGNED_FOR);
		assert!(url.as_str().starts_with("http://127.0.0.1:9000/backups/obsidian/a?"));
		assert!(url.query().unwrap().contains("X-Amz-Signature="));
		let virtual_host = OffsiteConfig { endpoint: Some("https://s3.example.com".into()), path_style: false, ..config };
		let bucket = S3Bucket::new(&virtual_host).unwrap();
		assert_eq!(bucket.bucket.object_url("a").as_str(), "https://backups.s3.example.com/a");
	}
}
