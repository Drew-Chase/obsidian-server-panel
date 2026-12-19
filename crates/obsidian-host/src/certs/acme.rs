use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use instant_acme::{Account, AccountCredentials, AuthorizationStatus, ChallengeType, HttpClient, Identifier, NewAccount, NewOrder, OrderStatus, RetryPolicy};
use sha2::{Digest, Sha256};

use crate::dns::{DnsError, DnsSync};

const CHALLENGE_PREFIX: &str = "_acme-challenge.";

#[derive(Debug, thiserror::Error)]
pub enum AcmeError {
	#[error("ACME: {0}")]
	Acme(#[from] instant_acme::Error),
	#[error(transparent)]
	Dns(#[from] DnsError),
	#[error(transparent)]
	Io(#[from] std::io::Error),
	#[error("the ACME account file could not be read: {0}")]
	Account(#[from] serde_json::Error),
	#[error("the ACME order {0}")]
	Order(String),
}

/// Builds a custom HTTP client, for tests against a plain-HTTP mock CA.
pub type HttpFactory = Arc<dyn Fn() -> Box<dyn HttpClient> + Send + Sync>;

/// Gets certificates through DNS-01, writing the challenge TXT records through [`DnsSync`].
pub struct AcmeClient {
	directory: String,
	email: Option<String>,
	account_dir: PathBuf,
	propagation: Duration,
	poll: RetryPolicy,
	http: Option<HttpFactory>,
}

impl AcmeClient {
	pub fn new(directory: &str, email: Option<&str>, account_dir: PathBuf, propagation: Duration) -> Self {
		Self {
			directory: directory.to_owned(),
			email: email.map(str::to_owned),
			account_dir,
			propagation,
			poll: RetryPolicy::new().initial_delay(Duration::from_secs(2)).backoff(1.5).timeout(Duration::from_secs(300)),
			http: None,
		}
	}

	pub fn with_http(mut self, http: HttpFactory, poll: RetryPolicy) -> Self {
		self.http = Some(http);
		self.poll = poll;
		self
	}

	fn builder(&self) -> Result<instant_acme::AccountBuilder, AcmeError> {
		match &self.http {
			Some(http) => Ok(Account::builder_with_http(http())),
			None => Ok(Account::builder()?),
		}
	}

	/// One account file per directory, so switching between staging and production never reuses the other's key.
	fn account_file(&self) -> PathBuf {
		let digest = hex::encode(Sha256::digest(self.directory.as_bytes()));
		self.account_dir.join(format!("acme-account-{}.json", &digest[..16]))
	}

	async fn account(&self) -> Result<Account, AcmeError> {
		let file = self.account_file();
		if let Ok(json) = tokio::fs::read_to_string(&file).await {
			let credentials: AccountCredentials = serde_json::from_str(&json)?;
			return Ok(self.builder()?.from_credentials(credentials).await?);
		}
		let contact = self.email.as_deref().map(|email| format!("mailto:{email}"));
		let contacts: Vec<&str> = contact.iter().map(String::as_str).collect();
		let new = NewAccount { contact: &contacts, terms_of_service_agreed: true, only_return_existing: false };
		let (account, credentials) = self.builder()?.create(&new, self.directory.clone(), None).await?;
		tokio::fs::create_dir_all(&self.account_dir).await?;
		write_private(&file, serde_json::to_string(&credentials)?.as_bytes()).await?;
		tracing::info!(directory = self.directory, "registered an ACME account");
		Ok(account)
	}

	/// Orders a certificate for `names`, answering every DNS-01 challenge, and returns the PEM
	/// chain and private key. The TXT records are removed whether or not the order succeeds.
	pub async fn issue(&self, names: &[String], dns: &DnsSync) -> Result<(String, String), AcmeError> {
		let account = self.account().await?;
		let identifiers: Vec<Identifier> = names.iter().map(|name| Identifier::Dns(name.clone())).collect();
		let mut order = account.new_order(&NewOrder::new(&identifiers)).await?;
		let mut records = Vec::new();
		let result = self.complete(&mut order, dns, &mut records).await;
		for id in records {
			if let Err(error) = dns.remove_record(&id).await {
				tracing::warn!(%error, record = id, "could not remove an ACME challenge record");
			}
		}
		result
	}

	async fn complete(&self, order: &mut instant_acme::Order, dns: &DnsSync, records: &mut Vec<String>) -> Result<(String, String), AcmeError> {
		let mut cleared = Vec::new();
		let mut authorizations = order.authorizations();
		while let Some(authorization) = authorizations.next().await {
			let mut authorization = authorization?;
			match authorization.status {
				AuthorizationStatus::Pending => {}
				AuthorizationStatus::Valid => continue,
				status => return Err(AcmeError::Order(format!("has an authorization in state {status:?}"))),
			}
			let Identifier::Dns(base) = authorization.identifier().identifier.clone() else {
				return Err(AcmeError::Order("asked for a non-DNS identifier".to_owned()));
			};
			let name = format!("{CHALLENGE_PREFIX}{base}");
			if !cleared.contains(&name) {
				dns.clear_txt(&name).await?;
				cleared.push(name.clone());
			}
			let challenge = authorization.challenge(ChallengeType::Dns01).ok_or_else(|| AcmeError::Order("offers no DNS-01 challenge".to_owned()))?;
			records.push(dns.add_txt(&name, &challenge.key_authorization().dns_value()).await?);
		}
		if !self.propagation.is_zero() {
			tokio::time::sleep(self.propagation).await;
		}
		let mut authorizations = order.authorizations();
		while let Some(authorization) = authorizations.next().await {
			let mut authorization = authorization?;
			if authorization.status != AuthorizationStatus::Pending {
				continue;
			}
			if let Some(mut challenge) = authorization.challenge(ChallengeType::Dns01) {
				challenge.set_ready().await?;
			}
		}
		let status = order.poll_ready(&self.poll).await?;
		if status != OrderStatus::Ready {
			return Err(AcmeError::Order(format!("ended in state {status:?} instead of ready")));
		}
		let key = order.finalize().await?;
		let chain = order.poll_certificate(&self.poll).await?;
		Ok((chain, key))
	}
}

async fn write_private(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
	let mut options = tokio::fs::OpenOptions::new();
	options.write(true).create(true).truncate(true);
	#[cfg(unix)]
	options.mode(0o600);
	use tokio::io::AsyncWriteExt;
	let mut file = options.open(path).await?;
	file.write_all(contents).await?;
	file.sync_all().await
}

#[cfg(test)]
#[path = "acme_tests.rs"]
mod tests;
