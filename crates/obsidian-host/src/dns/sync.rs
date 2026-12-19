use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use obsidian_hosting_api::{AccountSlug, Domain};
use tokio::sync::Mutex;

use super::{DnsError, DnsProvider, DnsRecord, RecordSpec, RecordType};

/// The addresses account records point at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostAddresses {
	pub v4: Option<Ipv4Addr>,
	pub v6: Option<Ipv6Addr>,
}

impl HostAddresses {
	pub fn families(&self) -> usize {
		usize::from(self.v4.is_some()) + usize::from(self.v6.is_some())
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
	pub created: usize,
	pub updated: usize,
	pub deleted: usize,
}

/// The A and AAAA records every active account owns: its panel host and the wildcard below it.
pub fn desired_records(domain: &Domain, accounts: &[AccountSlug], addresses: HostAddresses) -> Vec<RecordSpec> {
	let mut records = Vec::new();
	for account in accounts {
		for name in domain.account_record_names(account) {
			if let Some(v4) = addresses.v4 {
				records.push(RecordSpec { kind: RecordType::A, name: name.clone(), content: v4.to_string() });
			}
			if let Some(v6) = addresses.v6 {
				records.push(RecordSpec { kind: RecordType::AAAA, name: name.clone(), content: v6.to_string() });
			}
		}
	}
	records
}

/// Makes the zone match the registry. Passes are serialised, so two of them never create the same record twice.
pub struct DnsSync {
	provider: Arc<dyn DnsProvider>,
	domain: Domain,
	record_limit: usize,
	lock: Mutex<()>,
}

impl DnsSync {
	pub fn new(provider: Arc<dyn DnsProvider>, domain: Domain, record_limit: usize) -> Self {
		Self { provider, domain, record_limit, lock: Mutex::new(()) }
	}

	pub fn provider(&self) -> &Arc<dyn DnsProvider> {
		&self.provider
	}

	/// Refuses an account whose records would not fit in the zone.
	pub async fn ensure_room(&self, addresses: HostAddresses) -> Result<(), DnsError> {
		let wanted = 2 * addresses.families();
		let total = self.provider.list().await?.total;
		if total + wanted > self.record_limit {
			return Err(DnsError::RecordLimit { total, limit: self.record_limit, wanted });
		}
		Ok(())
	}

	/// Creates missing account records, re-points changed ones, and deletes managed records of
	/// accounts that are gone or suspended. Records the agent did not create are left alone unless
	/// they sit on an account's own name. Without any host address it refuses, because a failed
	/// address lookup would otherwise delete every account's records.
	pub async fn reconcile(&self, accounts: &[AccountSlug], addresses: HostAddresses) -> Result<SyncReport, DnsError> {
		if addresses.families() == 0 {
			return Err(DnsError::NoAddress);
		}
		let _pass = self.lock.lock().await;
		let desired = desired_records(&self.domain, accounts, addresses);
		let wanted: BTreeSet<(RecordType, &str)> = desired.iter().map(|record| (record.kind, record.name.as_str())).collect();
		let suffix = format!(".{}", self.domain);
		let mut existing: BTreeMap<(RecordType, String), Vec<DnsRecord>> = BTreeMap::new();
		for record in self.provider.list().await?.records {
			if !matches!(record.kind, RecordType::A | RecordType::AAAA) {
				continue;
			}
			let ours = wanted.contains(&(record.kind, record.name.as_str())) || (record.managed && record.name.ends_with(&suffix));
			if ours {
				existing.entry((record.kind, record.name.clone())).or_default().push(record);
			}
		}
		let mut report = SyncReport::default();
		for spec in &desired {
			let mut group = existing.remove(&(spec.kind, spec.name.clone())).unwrap_or_default();
			group.sort_by_key(|record| (!same_address(&record.content, &spec.content), !record.managed));
			let mut rest = group.into_iter();
			match rest.next() {
				None => {
					self.provider.create(spec).await?;
					report.created += 1;
				}
				Some(first) if !same_address(&first.content, &spec.content) || !first.managed => {
					self.provider.update(&first.id, spec).await?;
					report.updated += 1;
				}
				Some(_) => {}
			}
			for duplicate in rest {
				self.provider.delete(&duplicate.id).await?;
				report.deleted += 1;
			}
		}
		for stale in existing.into_values().flatten().filter(|record| record.managed) {
			self.provider.delete(&stale.id).await?;
			report.deleted += 1;
		}
		Ok(report)
	}

	/// Writes an ACME challenge value and returns the record's id.
	pub async fn add_txt(&self, name: &str, value: &str) -> Result<String, DnsError> {
		let record = self.provider.create(&RecordSpec { kind: RecordType::TXT, name: name.to_owned(), content: value.to_owned() }).await?;
		Ok(record.id)
	}

	pub async fn remove_record(&self, id: &str) -> Result<(), DnsError> {
		self.provider.delete(id).await
	}

	/// Deletes managed TXT records left at `name` by an order that did not finish.
	pub async fn clear_txt(&self, name: &str) -> Result<(), DnsError> {
		for record in self.provider.list().await?.records {
			if record.kind == RecordType::TXT && record.managed && record.name == name {
				self.provider.delete(&record.id).await?;
			}
		}
		Ok(())
	}
}

fn same_address(current: &str, wanted: &str) -> bool {
	match (current.parse::<IpAddr>(), wanted.parse::<IpAddr>()) {
		(Ok(current), Ok(wanted)) => current == wanted,
		_ => current == wanted,
	}
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
