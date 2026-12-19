use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};
use url::Url;
use utoipa::ToSchema;

use crate::model::RetentionPolicy;

const DEFAULT_REGION: &str = "us-east-1";
const DEFAULT_PREFIX: &str = "obsidian";
const MIN_PASSPHRASE: usize = 12;

/// Where off-site copies of backups go: any S3-compatible bucket, such as AWS S3, Cloudflare R2, Backblaze B2, Wasabi
/// or MinIO. Every object is encrypted on this machine with a key derived from `passphrase` before it is sent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct OffsiteConfig {
	/// The S3 API address, for example `https://<account>.r2.cloudflarestorage.com`. Empty for AWS, which derives it
	/// from the region.
	pub endpoint: Option<String>,
	/// `auto` for Cloudflare R2.
	pub region: String,
	pub bucket: String,
	/// The folder inside the bucket that holds this panel's backups.
	pub prefix: String,
	pub access_key_id: String,
	pub secret_access_key: String,
	/// Puts the bucket in the path instead of the host name. MinIO and most self-hosted servers need it.
	pub path_style: bool,
	/// Encrypts the backups. Without it they cannot be read, so keep it somewhere safe.
	pub passphrase: String,
	pub keep_hourly: u32,
	pub keep_daily: u32,
	pub keep_weekly: u32,
	pub keep_monthly: u32,
	/// Caps transfers to and from the bucket, in megabits per second. `0` means no cap.
	pub bandwidth_mbps: u32,
	/// Copies every manual and scheduled backup off-site as soon as it is taken.
	pub auto_upload: bool,
}

impl std::fmt::Debug for OffsiteConfig {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("OffsiteConfig")
			.field("endpoint", &self.endpoint)
			.field("region", &self.region)
			.field("bucket", &self.bucket)
			.field("prefix", &self.prefix)
			.finish_non_exhaustive()
	}
}

impl Default for OffsiteConfig {
	fn default() -> Self {
		let retention = RetentionPolicy::default();
		Self {
			endpoint: None,
			region: DEFAULT_REGION.into(),
			bucket: String::new(),
			prefix: DEFAULT_PREFIX.into(),
			access_key_id: String::new(),
			secret_access_key: String::new(),
			path_style: false,
			passphrase: String::new(),
			keep_hourly: retention.keep_hourly,
			keep_daily: retention.keep_daily,
			keep_weekly: retention.keep_weekly,
			keep_monthly: retention.keep_monthly,
			bandwidth_mbps: 0,
			auto_upload: true,
		}
	}
}

impl OffsiteConfig {
	pub fn retention(&self) -> RetentionPolicy {
		RetentionPolicy {
			keep_hourly: self.keep_hourly,
			keep_daily: self.keep_daily,
			keep_weekly: self.keep_weekly,
			keep_monthly: self.keep_monthly,
		}
	}

	/// Trims the text fields and checks that the target can be used.
	pub fn normalized(mut self) -> Result<Self> {
		self.endpoint = self.endpoint.map(|endpoint| endpoint.trim().trim_end_matches('/').to_owned()).filter(|e| !e.is_empty());
		self.region = self.region.trim().to_owned();
		if self.region.is_empty() {
			self.region = DEFAULT_REGION.into();
		}
		self.bucket = self.bucket.trim().to_owned();
		self.prefix = self.prefix.trim().trim_matches('/').to_owned();
		self.access_key_id = self.access_key_id.trim().to_owned();
		self.secret_access_key = self.secret_access_key.trim().to_owned();
		if self.bucket.is_empty() {
			return Err(invalid("enter the bucket name"));
		}
		if self.access_key_id.is_empty() || self.secret_access_key.is_empty() {
			return Err(invalid("enter the access key ID and the secret access key"));
		}
		if self.passphrase.chars().count() < MIN_PASSPHRASE {
			return Err(invalid(&format!("the encryption passphrase needs at least {MIN_PASSPHRASE} characters")));
		}
		if !self.prefix.is_empty() && self.prefix.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
			return Err(invalid("the folder in the bucket cannot contain empty, `.` or `..` parts"));
		}
		self.endpoint_url()?;
		Ok(self)
	}

	pub(crate) fn endpoint_url(&self) -> Result<Url> {
		let endpoint = match &self.endpoint {
			Some(endpoint) => endpoint.clone(),
			None => format!("https://s3.{}.amazonaws.com", self.region),
		};
		let url = Url::parse(&endpoint).map_err(|error| invalid(&format!("the endpoint is not a valid address: {error}")))?;
		if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
			return Err(invalid("the endpoint must start with https:// or http:// and name a host"));
		}
		Ok(url)
	}

	pub(crate) fn bytes_per_second(&self) -> Option<u64> {
		(self.bandwidth_mbps > 0).then(|| u64::from(self.bandwidth_mbps) * 1_000_000 / 8)
	}

	/// Fills in the secrets left blank from `stored`, so a form can be saved without typing them again.
	pub fn keep_secrets_from(mut self, stored: Option<&OffsiteConfig>) -> Self {
		if let Some(stored) = stored {
			if self.secret_access_key.trim().is_empty() {
				self.secret_access_key = stored.secret_access_key.clone();
			}
			if self.passphrase.is_empty() {
				self.passphrase = stored.passphrase.clone();
			}
		}
		self
	}

	pub fn view(&self) -> OffsiteView {
		OffsiteView {
			endpoint: self.endpoint.clone(),
			region: self.region.clone(),
			bucket: self.bucket.clone(),
			prefix: self.prefix.clone(),
			access_key_id: self.access_key_id.clone(),
			secret_set: !self.secret_access_key.is_empty(),
			path_style: self.path_style,
			passphrase_set: !self.passphrase.is_empty(),
			keep_hourly: self.keep_hourly,
			keep_daily: self.keep_daily,
			keep_weekly: self.keep_weekly,
			keep_monthly: self.keep_monthly,
			bandwidth_mbps: self.bandwidth_mbps,
			auto_upload: self.auto_upload,
		}
	}
}

/// The off-site target as the panel shows it, without the secrets.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct OffsiteView {
	pub endpoint: Option<String>,
	pub region: String,
	pub bucket: String,
	pub prefix: String,
	pub access_key_id: String,
	pub secret_set: bool,
	pub path_style: bool,
	pub passphrase_set: bool,
	pub keep_hourly: u32,
	pub keep_daily: u32,
	pub keep_weekly: u32,
	pub keep_monthly: u32,
	pub bandwidth_mbps: u32,
	pub auto_upload: bool,
}

fn invalid(message: &str) -> CommonError {
	CommonError::Invalid(message.to_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn filled() -> OffsiteConfig {
		OffsiteConfig {
			bucket: " backups ".into(),
			access_key_id: "key".into(),
			secret_access_key: "secret".into(),
			passphrase: "correct horse battery".into(),
			prefix: "/panel/one/".into(),
			endpoint: Some("https://minio.example.com:9000/".into()),
			..OffsiteConfig::default()
		}
	}

	#[test]
	fn text_fields_are_trimmed() {
		let config = filled().normalized().unwrap();
		assert_eq!(config.bucket, "backups");
		assert_eq!(config.prefix, "panel/one");
		assert_eq!(config.endpoint.as_deref(), Some("https://minio.example.com:9000"));
	}

	#[test]
	fn aws_needs_no_endpoint() {
		let config = OffsiteConfig { endpoint: None, region: "eu-west-2".into(), ..filled() }.normalized().unwrap();
		assert_eq!(config.endpoint_url().unwrap().as_str(), "https://s3.eu-west-2.amazonaws.com/");
	}

	#[test]
	fn unusable_targets_are_refused() {
		assert!(OffsiteConfig { passphrase: "short".into(), ..filled() }.normalized().is_err());
		assert!(OffsiteConfig { bucket: "  ".into(), ..filled() }.normalized().is_err());
		assert!(OffsiteConfig { endpoint: Some("ftp://example.com".into()), ..filled() }.normalized().is_err());
		assert!(OffsiteConfig { prefix: "a/../b".into(), ..filled() }.normalized().is_err());
	}

	#[test]
	fn blank_secrets_keep_the_stored_ones() {
		let stored = filled();
		let edited = OffsiteConfig { secret_access_key: String::new(), passphrase: String::new(), ..filled() };
		let merged = edited.keep_secrets_from(Some(&stored));
		assert_eq!(merged.secret_access_key, "secret");
		assert_eq!(merged.passphrase, "correct horse battery");
	}

	#[test]
	fn bandwidth_is_converted_to_bytes() {
		assert_eq!(OffsiteConfig { bandwidth_mbps: 8, ..filled() }.bytes_per_second(), Some(1_000_000));
		assert_eq!(filled().bytes_per_second(), None);
	}
}
