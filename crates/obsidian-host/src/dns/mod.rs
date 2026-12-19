//! Account DNS records and ACME TXT records, behind [`DnsProvider`] so another provider can follow Cloudflare.

mod cloudflare;
mod sync;

use std::fmt;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub use self::cloudflare::Cloudflare;
pub use self::sync::{DnsSync, HostAddresses, SyncReport, desired_records};

/// Marks the records the agent owns, so drift repair never deletes anything else in the zone.
pub const MANAGED_COMMENT: &str = "managed by obsidian-host";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RecordType {
	A,
	AAAA,
	TXT,
	#[serde(other)]
	Other,
}

impl fmt::Display for RecordType {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(match self {
			Self::A => "A",
			Self::AAAA => "AAAA",
			Self::TXT => "TXT",
			Self::Other => "other",
		})
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSpec {
	pub kind: RecordType,
	pub name: String,
	pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRecord {
	pub id: String,
	pub kind: RecordType,
	pub name: String,
	pub content: String,
	pub managed: bool,
}

/// The zone's records, and how many it holds in total, of every type.
#[derive(Debug, Clone, Default)]
pub struct ZoneRecords {
	pub records: Vec<DnsRecord>,
	pub total: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum DnsError {
	#[error("the DNS provider could not be reached: {0}")]
	Http(#[from] reqwest::Error),
	#[error("the DNS provider answered {status}: {message}")]
	Api { status: u16, message: String },
	#[error("the zone holds {total} of {limit} records, so {wanted} more do not fit")]
	RecordLimit { total: usize, limit: usize, wanted: usize },
	#[error("the host has no public address to point account records at; set public_ipv4 or public_ipv6")]
	NoAddress,
}

impl DnsError {
	fn retryable(&self) -> bool {
		match self {
			Self::Http(error) => error.is_timeout() || error.is_connect(),
			Self::Api { status, .. } => *status == 429 || *status >= 500,
			Self::RecordLimit { .. } | Self::NoAddress => false,
		}
	}
}

#[async_trait]
pub trait DnsProvider: Send + Sync + 'static {
	async fn list(&self) -> Result<ZoneRecords, DnsError>;
	/// Creates a DNS-only record marked with [`MANAGED_COMMENT`].
	async fn create(&self, record: &RecordSpec) -> Result<DnsRecord, DnsError>;
	async fn update(&self, id: &str, record: &RecordSpec) -> Result<DnsRecord, DnsError>;
	/// Succeeds when the record is already gone.
	async fn delete(&self, id: &str) -> Result<(), DnsError>;
}

#[cfg(test)]
pub(crate) mod fake;
