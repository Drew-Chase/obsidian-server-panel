use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;

use obsidian_hosting_api::{AccountSlug, AccountSpec, AdminSpec};

use crate::config::{HostConfig, Settings, TlsMode};
use crate::dns::DnsSync;
use crate::dns::fake::FakeDns;
use crate::host::Host;
use crate::ports::PortPool;
use crate::registry::Registry;
use crate::runtime::ContainerRuntime;
use crate::runtime::fake::FakeRuntime;
use crate::tiers::Tiers;

pub(crate) const SERVICE_TOKEN: &str = "billing-token-0123456789abcdef0123456789";
pub(crate) const HOST_IP: Ipv4Addr = Ipv4Addr::new(203, 0, 113, 10);

pub(crate) struct Harness {
	pub host: Arc<Host>,
	pub runtime: Arc<FakeRuntime>,
	pub dns: Arc<FakeDns>,
}

pub(crate) fn settings() -> Settings {
	let mut config = HostConfig { domain: Some("example.com".to_owned()), service_token: SERVICE_TOKEN.to_owned(), public_ipv4: Some(HOST_IP), ..HostConfig::default() };
	config.docker.port_pool = PortPool { start: 30000, end: 30019 };
	config.docker.subnet = "172.30.0.0/24".parse().unwrap();
	config.docker.env.insert("OBSIDIAN_SMTP_HOST".to_owned(), "mail.example.com".to_owned());
	config.docker.env.insert("OBSIDIAN_HOSTED_ACCOUNT".to_owned(), "spoofed".to_owned());
	config.tls.mode = TlsMode::SelfSigned;
	config.validate(Path::new("/etc/obsidian-host/host.toml")).unwrap()
}

pub(crate) async fn harness() -> Harness {
	let settings = settings();
	let runtime = Arc::new(FakeRuntime::default());
	let network = runtime.ensure_network("obsidian-hosting", settings.config.docker.subnet).await.unwrap();
	let dns = Arc::new(FakeDns::default());
	let sync = Arc::new(DnsSync::new(dns.clone(), settings.domain.clone(), 200));
	let tiers = Tiers::parse(include_str!("../tiers.toml")).unwrap();
	let registry = Registry::in_memory().await.unwrap();
	let host = Arc::new(Host::new(settings, tiers, registry, runtime.clone(), Some(sync), network));
	Harness { host, runtime, dns }
}

pub(crate) fn spec(slug: &str, tier: &str) -> AccountSpec {
	AccountSpec {
		slug: AccountSlug::parse(slug).unwrap(),
		tier: tier.to_owned(),
		admin: AdminSpec { username: "owner".to_owned(), email: "owner@example.org".to_owned(), password: "correct horse".to_owned() },
	}
}
