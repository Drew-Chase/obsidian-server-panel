use std::sync::Arc;

use super::*;
use crate::dns::fake::FakeDns;

fn domain() -> Domain {
	Domain::parse("example.com").unwrap()
}

fn accounts(names: &[&str]) -> Vec<AccountSlug> {
	names.iter().map(|name| AccountSlug::parse(name).unwrap()).collect()
}

fn v4(ip: &str) -> HostAddresses {
	HostAddresses { v4: Some(ip.parse().unwrap()), v6: None }
}

fn sync(dns: &Arc<FakeDns>, limit: usize) -> DnsSync {
	DnsSync::new(dns.clone(), domain(), limit)
}

#[test]
fn each_account_owns_two_names_per_address_family() {
	let both = HostAddresses { v4: Some("203.0.113.10".parse().unwrap()), v6: Some("2001:db8::10".parse().unwrap()) };
	let records = desired_records(&domain(), &accounts(&["drew"]), both);
	let mut names: Vec<_> = records.iter().map(|record| (record.kind, record.name.as_str())).collect();
	names.sort();
	assert_eq!(names, [
		(RecordType::A, "*.drew.example.com"),
		(RecordType::A, "drew.example.com"),
		(RecordType::AAAA, "*.drew.example.com"),
		(RecordType::AAAA, "drew.example.com"),
	]);
	assert!(desired_records(&domain(), &accounts(&["drew"]), HostAddresses::default()).is_empty());
}

#[tokio::test]
async fn creates_then_does_nothing_when_in_sync() {
	let dns = Arc::new(FakeDns::default());
	let sync = sync(&dns, 200);
	let report = sync.reconcile(&accounts(&["drew", "sam"]), v4("203.0.113.10")).await.unwrap();
	assert_eq!(report, SyncReport { created: 4, updated: 0, deleted: 0 });
	assert_eq!(sync.reconcile(&accounts(&["drew", "sam"]), v4("203.0.113.10")).await.unwrap(), SyncReport::default());
}

#[tokio::test]
async fn a_new_host_address_re_points_every_account() {
	let dns = Arc::new(FakeDns::default());
	let sync = sync(&dns, 200);
	sync.reconcile(&accounts(&["drew", "sam"]), v4("203.0.113.10")).await.unwrap();
	let report = sync.reconcile(&accounts(&["drew", "sam"]), v4("198.51.100.20")).await.unwrap();
	assert_eq!(report, SyncReport { created: 0, updated: 4, deleted: 0 });
	assert!(dns.snapshot().iter().all(|record| record.content == "198.51.100.20"));
}

#[tokio::test]
async fn repairs_drift_without_touching_other_records() {
	let dns = Arc::new(FakeDns::default());
	dns.insert(RecordType::A, "www.example.com", "192.0.2.1", false);
	dns.insert(RecordType::A, "old.example.com", "203.0.113.10", true);
	dns.insert(RecordType::A, "*.old.example.com", "203.0.113.10", true);
	dns.insert(RecordType::A, "drew.example.com", "192.0.2.99", false);
	dns.insert(RecordType::A, "drew.example.com", "203.0.113.10", true);
	dns.insert(RecordType::AAAA, "drew.example.com", "2001:db8::1", true);
	dns.insert(RecordType::TXT, "_acme-challenge.example.com", "token", true);
	dns.insert(RecordType::A, "other.example.org", "203.0.113.10", true);
	let report = sync(&dns, 200).reconcile(&accounts(&["drew"]), v4("203.0.113.10")).await.unwrap();
	assert_eq!(report, SyncReport { created: 1, updated: 0, deleted: 4 });
	assert_eq!(dns.named(RecordType::A, "drew.example.com"), ["203.0.113.10"], "the account's own name is cleaned of strays");
	assert_eq!(dns.named(RecordType::A, "*.drew.example.com"), ["203.0.113.10"]);
	assert!(dns.named(RecordType::AAAA, "drew.example.com").is_empty(), "no IPv6 now, so no AAAA");
	assert!(dns.named(RecordType::A, "old.example.com").is_empty(), "a deleted account's records go");
	assert_eq!(dns.named(RecordType::A, "www.example.com"), ["192.0.2.1"], "records the agent did not make stay");
	assert_eq!(dns.named(RecordType::TXT, "_acme-challenge.example.com"), ["token"]);
	assert_eq!(dns.named(RecordType::A, "other.example.org"), ["203.0.113.10"], "nothing outside the domain is touched");
}

#[tokio::test]
async fn an_adopted_record_is_marked_as_managed() {
	let dns = Arc::new(FakeDns::default());
	dns.insert(RecordType::A, "drew.example.com", "203.0.113.10", false);
	let report = sync(&dns, 200).reconcile(&accounts(&["drew"]), v4("203.0.113.10")).await.unwrap();
	assert_eq!(report.updated, 1);
	assert!(dns.snapshot().iter().all(|record| record.managed));
}

#[tokio::test]
async fn refuses_accounts_that_would_overflow_the_zone() {
	let dns = Arc::new(FakeDns::default());
	*dns.extra.lock().unwrap() = 197;
	let sync = sync(&dns, 200);
	let error = sync.ensure_room(v4("203.0.113.10")).await;
	assert!(error.is_ok());
	*dns.extra.lock().unwrap() = 199;
	let error = sync.ensure_room(v4("203.0.113.10")).await.unwrap_err();
	assert!(matches!(error, DnsError::RecordLimit { total: 199, limit: 200, wanted: 2 }));
}

#[tokio::test]
async fn challenge_records_are_added_and_cleared() {
	let dns = Arc::new(FakeDns::default());
	let sync = sync(&dns, 200);
	let id = sync.add_txt("_acme-challenge.example.com", "one").await.unwrap();
	sync.add_txt("_acme-challenge.example.com", "two").await.unwrap();
	dns.insert(RecordType::TXT, "_acme-challenge.example.com", "hand-made", false);
	sync.remove_record(&id).await.unwrap();
	assert_eq!(dns.named(RecordType::TXT, "_acme-challenge.example.com"), ["hand-made", "two"]);
	sync.clear_txt("_acme-challenge.example.com").await.unwrap();
	assert_eq!(dns.named(RecordType::TXT, "_acme-challenge.example.com"), ["hand-made"]);
}

#[tokio::test]
async fn a_host_without_addresses_keeps_every_record() {
	let dns = Arc::new(FakeDns::default());
	let sync = sync(&dns, 200);
	sync.reconcile(&accounts(&["drew"]), v4("203.0.113.10")).await.unwrap();
	let error = sync.reconcile(&accounts(&["drew"]), HostAddresses::default()).await.unwrap_err();
	assert!(matches!(error, DnsError::NoAddress));
	assert_eq!(dns.named(RecordType::A, "drew.example.com"), ["203.0.113.10"]);
}
