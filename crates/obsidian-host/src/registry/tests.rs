use std::net::Ipv4Addr;

use ipnet::Ipv4Net;
use obsidian_hosting_api::{AccountSlug, PortPurpose, RouteSet};

use super::*;
use crate::ports::PortPool;

const POOL: PortPool = PortPool { start: 40000, end: 40005 };
const NOW: i64 = 1_800_000_000;

fn slug(value: &str) -> AccountSlug {
	AccountSlug::parse(value).unwrap()
}

fn subnet() -> Ipv4Net {
	"10.9.0.0/29".parse().unwrap()
}

async fn add(registry: &Registry, name: &str, extra_ports: u16) -> Result<Account> {
	let slug = slug(name);
	let new = NewAccount { slug: &slug, tier: "starter", extra_ports, pool: POOL, subnet: subnet(), gateway: Ipv4Addr::new(10, 9, 0, 1) };
	registry.create_account(&new, NOW).await
}

#[tokio::test]
async fn accounts_get_addresses_and_ports_from_their_pools() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 2).await.unwrap();
	assert_eq!(drew.container_ip, Ipv4Addr::new(10, 9, 0, 2));
	assert_eq!(drew.state, AccountState::Active);
	let ports = registry.ports(drew.id).await.unwrap();
	assert_eq!(ports.iter().map(|port| (port.port, port.purpose)).collect::<Vec<_>>(), [
		(40000, PortPurpose::Sftp),
		(40001, PortPurpose::Extra),
		(40002, PortPurpose::Extra)
	]);
	let sam = add(&registry, "sam", 2).await.unwrap();
	assert_eq!(sam.container_ip, Ipv4Addr::new(10, 9, 0, 3));
	assert!(matches!(add(&registry, "kim", 2).await, Err(RegistryError::PortsExhausted { free: 0, wanted: 1 })));
	assert!(registry.account("kim").await.is_err(), "a failed create leaves nothing behind");
	assert_eq!(registry.leases().await.unwrap().len(), 6);
}

#[tokio::test]
async fn the_subnet_runs_out() {
	let registry = Registry::in_memory().await.unwrap();
	for name in ["a", "b", "c", "d", "e"] {
		add(&registry, name, 0).await.unwrap();
	}
	assert!(matches!(add(&registry, "f", 0).await, Err(RegistryError::SubnetExhausted)));
}

#[tokio::test]
async fn names_are_unique_and_held_after_a_deletion() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 1).await.unwrap();
	assert!(matches!(add(&registry, "drew", 1).await, Err(RegistryError::SlugTaken(_))));
	registry.delete_account(drew.id, Some("obsidian-acct-1"), NOW).await.unwrap();
	assert!(registry.ports(drew.id).await.unwrap().is_empty(), "ports go back to the pool");
	let held = add(&registry, "drew", 1).await;
	assert!(matches!(held, Err(RegistryError::SlugHeld(_, until)) if until == NOW + 7 * 24 * 3600));
	assert_eq!(registry.hold("drew", NOW).await.unwrap(), Some((None, NOW + 7 * 24 * 3600)));
	assert_eq!(registry.held_volume("drew", NOW).await.unwrap().as_deref(), Some("obsidian-acct-1"));
	registry.forget_held_volume("drew").await.unwrap();
	assert!(registry.held_volume("drew", NOW).await.unwrap().is_none());

	let later = NOW + 7 * 24 * 3600 + 1;
	assert_eq!(registry.prune_holds(later).await.unwrap(), 1);
	let slug = slug("drew");
	let new = NewAccount { slug: &slug, tier: "starter", extra_ports: 1, pool: POOL, subnet: subnet(), gateway: Ipv4Addr::new(10, 9, 0, 1) };
	let again = registry.create_account(&new, later).await.unwrap();
	assert_ne!(again.id, drew.id, "ids are never reused, so volumes never mix");
}

#[tokio::test]
async fn a_rename_holds_the_old_name_for_its_account_only() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 0).await.unwrap();
	let sam = add(&registry, "sam", 0).await.unwrap();
	assert!(matches!(registry.rename(drew.id, &slug("sam"), NOW).await, Err(RegistryError::SlugTaken(_))));
	let renamed = registry.rename(drew.id, &slug("andrew"), NOW).await.unwrap();
	assert_eq!(renamed.slug.as_str(), "andrew");
	assert_eq!(renamed.container_ip, drew.container_ip);
	assert!(matches!(registry.rename(sam.id, &slug("drew"), NOW).await, Err(RegistryError::SlugHeld(..))));
	assert!(registry.check_available(&slug("drew"), Some(drew.id), NOW).await.is_ok());
	let back = registry.rename(drew.id, &slug("drew"), NOW).await.unwrap();
	assert_eq!(back.slug.as_str(), "drew");
	assert!(registry.hold("drew", NOW).await.unwrap().is_none(), "taking the name back ends its hold");
	assert_eq!(registry.hold("andrew", NOW).await.unwrap().map(|(owner, _)| owner), Some(Some(drew.id)));
}

#[tokio::test]
async fn tiers_grow_and_shrink_the_ports() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 1).await.unwrap();
	let sam = add(&registry, "sam", 1).await.unwrap();
	registry.set_tier(drew.id, "pro", 3, POOL, NOW).await.unwrap();
	let ports: Vec<u16> = registry.ports(drew.id).await.unwrap().iter().map(|port| port.port).collect();
	assert_eq!(ports, [40000, 40001, 40004, 40005], "sam holds 40002 and 40003");
	assert!(matches!(registry.set_tier(sam.id, "pro", 3, POOL, NOW).await, Err(RegistryError::PortsExhausted { .. })));
	assert_eq!(registry.account_by_id(sam.id).await.unwrap().tier, "starter", "a failed change is rolled back");
	let shrunk = registry.set_tier(drew.id, "starter", 1, POOL, NOW).await.unwrap();
	assert_eq!(shrunk.tier, "starter");
	let ports: Vec<u16> = registry.ports(drew.id).await.unwrap().iter().map(|port| port.port).collect();
	assert_eq!(ports, [40000, 40001]);
}

#[tokio::test]
async fn tokens_are_hashed_and_replaced() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 0).await.unwrap();
	let first = registry.issue_token(drew.id, NOW).await.unwrap();
	assert_eq!(first.len(), 64);
	assert_eq!(registry.account_for_token(&first).await.unwrap().unwrap().id, drew.id);
	let second = registry.issue_token(drew.id, NOW).await.unwrap();
	assert!(registry.account_for_token(&first).await.unwrap().is_none());
	assert!(registry.account_for_token(&second).await.unwrap().is_some());
	let stored: Vec<String> = sqlx::query_scalar("SELECT hash FROM tokens").fetch_all(&registry.pool).await.unwrap();
	assert_eq!(stored, [token_hash(&second)]);
	registry.revoke_tokens(drew.id).await.unwrap();
	assert!(registry.account_for_token(&second).await.unwrap().is_none());
}

#[tokio::test]
async fn route_sets_are_stored_whole() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 0).await.unwrap();
	add(&registry, "sam", 0).await.unwrap();
	assert_eq!(registry.routes(drew.id).await.unwrap(), RouteSet::default());
	let set: RouteSet = serde_json::from_str(r#"{"routes":[{"slug":"survival","aliases":["old"],"internal_port":25570,"proxy_protocol":true}]}"#).unwrap();
	registry.store_routes(drew.id, &set, NOW).await.unwrap();
	assert_eq!(registry.routes(drew.id).await.unwrap(), set);
	registry.store_routes(drew.id, &RouteSet::default(), NOW).await.unwrap();
	assert_eq!(registry.routes(drew.id).await.unwrap(), RouteSet::default());
	registry.store_routes(drew.id, &set, NOW).await.unwrap();
	let all = registry.accounts_with_routes().await.unwrap();
	assert_eq!(all.len(), 2);
	assert_eq!(all[0].0.slug.as_str(), "drew");
	assert_eq!(all[0].1, set);
	assert_eq!(all[1].1, RouteSet::default());
	sqlx::query("UPDATE routes SET route_set = 'not json'").execute(&registry.pool).await.unwrap();
	assert_eq!(registry.accounts_with_routes().await.unwrap()[0].1, RouteSet::default(), "one unreadable set never blocks the table");
}

#[tokio::test]
async fn state_and_disk_usage_are_recorded() {
	let registry = Registry::in_memory().await.unwrap();
	let drew = add(&registry, "drew", 0).await.unwrap();
	let suspended = registry.set_state(drew.id, AccountState::Suspended, NOW + 5).await.unwrap();
	assert_eq!(suspended.state, AccountState::Suspended);
	assert_eq!(suspended.updated_at, NOW + 5);
	registry.set_disk_usage(drew.id, 5_000_000_000, NOW + 6).await.unwrap();
	let measured = registry.account("drew").await.unwrap();
	assert_eq!(measured.disk_used_bytes, Some(5_000_000_000));
	assert_eq!(measured.disk_checked_at, Some(NOW + 6));
}

#[tokio::test]
async fn a_file_registry_survives_reopening() {
	let dir = tempfile::tempdir().unwrap();
	let path = dir.path().join("nested").join("registry.db");
	let registry = Registry::open(&path).await.unwrap();
	add(&registry, "drew", 1).await.unwrap();
	registry.close().await;
	let reopened = Registry::open(&path).await.unwrap();
	assert_eq!(reopened.account("drew").await.unwrap().slug.as_str(), "drew");
	reopened.close().await;
}
