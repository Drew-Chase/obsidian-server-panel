use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use obsidian_hosting_api::{PortPurpose, RouteSet, env, parse_port_list};

use crate::dns::RecordType;
use crate::host::HostError;
use crate::registry::{AccountState, RegistryError};
use crate::testing::{HOST_IP, harness, spec};

fn routes(json: &str) -> RouteSet {
	serde_json::from_str(json).unwrap()
}

#[tokio::test]
async fn creating_starts_a_container_with_the_hosted_environment() {
	let h = harness().await;
	let (view, created) = h.host.create_account(&spec("drew", "starter")).await.unwrap();
	assert!(created);
	assert_eq!(view.state, AccountState::Active);
	assert_eq!(view.panel_url, "https://drew.example.com");
	assert_eq!(view.published_ports.len(), 3);
	assert_eq!(view.published_ports[0].purpose, PortPurpose::Sftp);

	let container = h.runtime.container("acct-drew").unwrap();
	assert!(container.running);
	let spec = container.spec;
	assert_eq!(spec.ip, Ipv4Addr::new(172, 30, 0, 2), "the gateway is .1");
	assert_eq!(spec.network, "obsidian-hosting");
	assert_eq!(spec.memory_bytes, (4096 + 1024 + 512) * 1024 * 1024);
	assert_eq!(spec.nano_cpus, 2_000_000_000);
	assert_eq!(spec.env[env::HOSTED_ACCOUNT], "drew", "the operator's extras never override the agent's variables");
	assert_eq!(spec.env["OBSIDIAN_SMTP_HOST"], "mail.example.com");
	assert_eq!(spec.env[env::HOST_AGENT_URL], "http://172.30.0.1:7401");
	let published = parse_port_list(&spec.env[env::PUBLISHED_PORTS]).unwrap();
	assert_eq!(published.iter().map(|port| port.port).collect::<Vec<_>>(), [30001, 30002]);
	assert_eq!(spec.env[env::SFTP_PUBLIC_PORT], "30000");
	assert_eq!(spec.secret_env[env::ADMIN_USERNAME], "owner");
	let token = &spec.secret_env[env::HOST_AGENT_TOKEN];
	assert_eq!(h.host.registry.account_for_token(token).await.unwrap().unwrap().slug.as_str(), "drew");

	assert_eq!(h.dns.named(RecordType::A, "drew.example.com"), [HOST_IP.to_string()]);
	assert_eq!(h.dns.named(RecordType::A, "*.drew.example.com"), [HOST_IP.to_string()]);
	assert_eq!(h.host.routes.load().panel("drew.example.com"), Some(SocketAddr::new(IpAddr::V4(spec.ip), 1421)));
}

#[tokio::test]
async fn repeating_a_create_finishes_it_without_a_second_account() {
	let h = harness().await;
	*h.runtime.fail_create.lock().unwrap() = true;
	let failed = h.host.create_account(&spec("drew", "starter")).await;
	assert!(matches!(failed, Err(HostError::Runtime(_))), "{failed:?}");
	*h.runtime.fail_create.lock().unwrap() = false;

	let (_, created) = h.host.create_account(&spec("drew", "starter")).await.unwrap();
	assert!(!created);
	assert!(h.runtime.container("acct-drew").unwrap().running);
	assert!(h.runtime.container("acct-drew").unwrap().spec.secret_env.contains_key(env::ADMIN_PASSWORD), "the retried create still bootstraps the admin");
	h.runtime.take_calls();
	let (_, created) = h.host.create_account(&spec("drew", "starter")).await.unwrap();
	assert!(!created);
	assert!(h.runtime.take_calls().is_empty(), "an up-to-date running container is left alone");
	h.runtime.containers.lock().unwrap().get_mut("acct-drew").unwrap().spec.image = "old-image".to_owned();
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	assert!(h.runtime.take_calls().is_empty(), "a repeated create never restarts a running panel");

	let other_tier = h.host.create_account(&spec("drew", "pro")).await;
	assert!(matches!(other_tier, Err(HostError::Conflict(_))));
	assert_eq!(h.host.registry.accounts().await.unwrap().len(), 1);
}

#[tokio::test]
async fn new_names_go_through_policy() {
	let h = harness().await;
	assert!(matches!(h.host.create_account(&spec("www", "starter")).await, Err(HostError::Invalid(_))));
	assert!(matches!(h.host.create_account(&spec("drew", "gold")).await, Err(HostError::UnknownTier(_))));
	let mut bad_admin = spec("drew", "starter");
	bad_admin.admin.email = "nobody".to_owned();
	assert!(matches!(h.host.create_account(&bad_admin).await, Err(HostError::Invalid(_))));
}

#[tokio::test]
async fn changing_tier_recreates_the_container_and_says_so() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	let old_token = h.runtime.container("acct-drew").unwrap().spec.secret_env[env::HOST_AGENT_TOKEN].clone();
	let change = h.host.change_tier("drew", "pro").await.unwrap();
	assert!(change.restarted);
	assert_eq!(change.account.tier, "pro");
	assert_eq!(change.account.published_ports.len(), 9);
	let spec = h.runtime.container("acct-drew").unwrap().spec;
	assert_eq!(parse_port_list(&spec.env[env::PUBLISHED_PORTS]).unwrap().len(), 8);
	assert_eq!(spec.env[env::MEMORY_LIMIT_MB], "16384");
	assert!(!spec.secret_env.contains_key(env::ADMIN_PASSWORD), "recreated containers drop the admin bootstrap");
	assert!(h.host.registry.account_for_token(&old_token).await.unwrap().is_none(), "the old container's token stops working");

	let change = h.host.change_tier("drew", "pro").await.unwrap();
	assert!(!change.restarted, "the same tier again changes nothing");
	let change = h.host.change_tier("drew", "starter").await.unwrap();
	assert_eq!(change.account.published_ports.iter().map(|port| port.port).collect::<Vec<_>>(), [30000, 30001, 30002]);
}

#[tokio::test]
async fn suspending_unroutes_and_removes_dns_then_resume_restores() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	let account = h.host.registry.account("drew").await.unwrap();
	h.host.push_routes(&account, &routes(r#"{"routes":[{"slug":"survival","internal_port":25570}]}"#)).await.unwrap();
	assert!(h.host.routes.load().java("survival.drew.example.com").is_some());

	let view = h.host.suspend("drew").await.unwrap();
	assert_eq!(view.state, AccountState::Suspended);
	assert!(!h.runtime.container("acct-drew").unwrap().running);
	assert!(h.host.routes.load().java("survival.drew.example.com").is_none());
	assert!(h.host.routes.load().panel("drew.example.com").is_none());
	assert!(h.dns.snapshot().is_empty());
	h.host.suspend("drew").await.unwrap();

	h.host.resume("drew").await.unwrap();
	assert!(h.runtime.container("acct-drew").unwrap().running);
	assert!(h.host.routes.load().java("survival.drew.example.com").is_some());
	assert_eq!(h.dns.snapshot().len(), 2);
}

#[tokio::test]
async fn renaming_moves_the_container_and_holds_the_old_name() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	let volume = h.runtime.container("acct-drew").unwrap().spec.volume;
	let change = h.host.rename("drew", "andrew").await.unwrap();
	assert!(change.restarted);
	assert_eq!(h.runtime.names(), ["acct-andrew"]);
	let spec = h.runtime.container("acct-andrew").unwrap().spec;
	assert_eq!(spec.volume, volume, "the data volume follows the account");
	assert_eq!(spec.env[env::PUBLIC_URL], "https://andrew.example.com");
	assert!(h.dns.named(RecordType::A, "drew.example.com").is_empty());
	assert_eq!(h.dns.named(RecordType::A, "andrew.example.com").len(), 1);

	let taken = h.host.create_account(&spec_for("drew")).await;
	assert!(matches!(taken, Err(HostError::Registry(RegistryError::SlugHeld(..)))), "{taken:?}");
	h.host.rename("andrew", "drew").await.unwrap();
	assert_eq!(h.runtime.names(), ["acct-drew"]);
}

#[tokio::test]
async fn a_repeated_rename_finishes_the_first_attempt() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	*h.runtime.fail_create.lock().unwrap() = true;
	assert!(h.host.rename("drew", "andrew").await.is_err());
	assert!(h.runtime.names().is_empty());
	*h.runtime.fail_create.lock().unwrap() = false;
	h.host.rename("drew", "andrew").await.unwrap();
	assert_eq!(h.runtime.names(), ["acct-andrew"]);
	assert!(matches!(h.host.rename("nobody", "andrew").await, Err(HostError::Registry(RegistryError::NotFound(_)))));
}

#[tokio::test]
async fn deleting_keeps_the_volume_unless_asked_and_can_be_repeated() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	h.host.create_account(&spec("sam", "starter")).await.unwrap();
	h.host.delete("drew", false).await.unwrap();
	assert_eq!(h.runtime.names(), ["acct-sam"]);
	assert!(h.runtime.volumes.lock().unwrap().contains_key("obsidian-acct-1"));
	assert!(h.dns.named(RecordType::A, "drew.example.com").is_empty());
	h.host.delete("drew", true).await.unwrap();
	assert!(!h.runtime.volumes.lock().unwrap().contains_key("obsidian-acct-1"), "a repeated delete removes the volume the first one kept");
	assert!(matches!(h.host.create_account(&spec("drew", "starter")).await, Err(HostError::Registry(RegistryError::SlugHeld(..)))));

	h.host.delete("sam", true).await.unwrap();
	assert!(!h.runtime.volumes.lock().unwrap().contains_key("obsidian-acct-2"));
	assert!(matches!(h.host.delete("nobody", false).await, Err(HostError::Registry(RegistryError::NotFound(_)))));
}

#[tokio::test]
async fn startup_reconcile_never_restarts_running_containers() {
	let h = harness().await;
	h.host.create_account(&spec("drew", "starter")).await.unwrap();
	h.host.create_account(&spec("sam", "starter")).await.unwrap();
	h.runtime.containers.lock().unwrap().get_mut("acct-drew").unwrap().spec.image = "old-image".to_owned();
	h.runtime.containers.lock().unwrap().get_mut("acct-sam").unwrap().running = false;
	h.runtime.take_calls();
	h.host.reconcile_all().await.unwrap();
	assert_eq!(h.runtime.take_calls(), ["start acct-sam"]);
}

fn spec_for(slug: &str) -> obsidian_hosting_api::AccountSpec {
	spec(slug, "starter")
}
