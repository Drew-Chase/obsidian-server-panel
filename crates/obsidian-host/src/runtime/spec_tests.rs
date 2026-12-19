use std::collections::BTreeMap;

use obsidian_hosting_api::{AccountLimits, AdminSpec, PortProtocol, parse_port_list};

use super::*;

fn ports() -> Vec<PublishedPort> {
	vec![
		PublishedPort { port: 30000, protocol: PortProtocol::Both, purpose: PortPurpose::Sftp },
		PublishedPort { port: 30001, protocol: PortProtocol::Udp, purpose: PortPurpose::Extra },
		PublishedPort { port: 30002, protocol: PortProtocol::Both, purpose: PortPurpose::Extra },
	]
}

fn inputs<'a>(ports: &'a [PublishedPort], limits: &'a AccountLimits, extra: &'a BTreeMap<String, String>, admin: Option<&'a AdminSpec>, domain: &'a Domain, account: &'a AccountSlug) -> EnvInputs<'a> {
	EnvInputs {
		domain,
		account,
		agent_url: "http://172.30.0.1:7401",
		token: "panel-token",
		ports,
		limits,
		public_url: "https://drew.example.com",
		gateway: Ipv4Addr::new(172, 30, 0, 1),
		admin,
		stop_grace_secs: 120,
		extra,
	}
}

#[test]
fn the_environment_is_what_a_hosted_panel_reads() {
	let (ports, domain, account) = (ports(), Domain::parse("example.com").unwrap(), AccountSlug::parse("drew").unwrap());
	let limits = AccountLimits { memory_mb: 4096, cpu_millicores: 2000, disk_gb: 20, published_ports: 2 };
	let extra = BTreeMap::from([("OBSIDIAN_DATABASE_HOST".to_owned(), "mysql://db".to_owned()), (env::HOST_AGENT_TOKEN.to_owned(), "forged".to_owned())]);
	let admin = AdminSpec { username: "owner".to_owned(), email: "owner@example.org".to_owned(), password: "secret".to_owned() };
	let (plain, secret) = account_env(&inputs(&ports, &limits, &extra, Some(&admin), &domain, &account));

	assert_eq!(plain[env::HOSTED_DOMAIN], "example.com");
	assert_eq!(plain[env::HOSTED_ACCOUNT], "drew");
	assert_eq!(plain[env::HOST_AGENT_URL], "http://172.30.0.1:7401");
	assert_eq!(plain[env::PUBLISHED_PORTS], "30001/udp,30002/both");
	assert_eq!(parse_port_list(&plain[env::PUBLISHED_PORTS]).unwrap(), ports[1..]);
	assert_eq!(plain[env::SFTP_PUBLIC_PORT], "30000");
	assert_eq!(plain[env::MEMORY_LIMIT_MB], "4096");
	assert_eq!(plain[env::DISK_QUOTA_GB], "20");
	assert_eq!(plain[env::PUBLIC_URL], "https://drew.example.com");
	assert_eq!(plain[env::TRUSTED_PROXIES], "172.30.0.1/32");
	assert_eq!(plain["OBSIDIAN_PORT"], "1421");
	assert_eq!(plain["OBSIDIAN_SFTP_PORT"], "2022");
	assert_eq!(plain["OBSIDIAN_STOP_GRACE_SECS"], "120");
	assert_eq!(plain["OBSIDIAN_DATABASE_HOST"], "mysql://db");
	assert!(!plain.contains_key(env::HOST_AGENT_TOKEN), "secrets never sit with the fingerprinted variables");
	assert_eq!(secret[env::HOST_AGENT_TOKEN], "panel-token");
	assert_eq!(secret[env::ADMIN_USERNAME], "owner");
	assert_eq!(secret[env::ADMIN_EMAIL], "owner@example.org");
	assert_eq!(secret[env::ADMIN_PASSWORD], "secret");

	let (_, without_admin) = account_env(&inputs(&ports, &limits, &extra, None, &domain, &account));
	assert_eq!(without_admin.keys().collect::<Vec<_>>(), [env::HOST_AGENT_TOKEN]);
}

#[test]
fn ports_map_to_the_same_number_and_sftp_to_the_panel() {
	let mappings = ContainerSpec::port_mappings(&ports());
	assert_eq!(mappings, [
		PortMapping { host: 30000, container: CONTAINER_SFTP_PORT, tcp: true, udp: false },
		PortMapping { host: 30001, container: 30001, tcp: false, udp: true },
		PortMapping { host: 30002, container: 30002, tcp: true, udp: true },
	]);
}

fn spec() -> ContainerSpec {
	ContainerSpec {
		name: "acct-drew".to_owned(),
		image: "ghcr.io/drew-chase/obsidian-server-panel:latest".to_owned(),
		volume: volume_name(7),
		network: "obsidian-hosting".to_owned(),
		ip: Ipv4Addr::new(172, 30, 0, 2),
		memory_bytes: 1 << 30,
		nano_cpus: 1_000_000_000,
		pids_limit: 4096,
		stop_timeout_secs: 120,
		publish_ip: String::new(),
		ports: ContainerSpec::port_mappings(&ports()),
		env: BTreeMap::from([("A".to_owned(), "1".to_owned())]),
		secret_env: BTreeMap::from([(env::HOST_AGENT_TOKEN.to_owned(), "one".to_owned())]),
		labels: BTreeMap::new(),
	}
}

#[test]
fn the_fingerprint_ignores_secrets_but_not_limits() {
	let base = spec();
	let mut new_token = spec();
	new_token.secret_env.insert(env::HOST_AGENT_TOKEN.to_owned(), "two".to_owned());
	assert_eq!(base.fingerprint(), new_token.fingerprint());
	let mut bigger = spec();
	bigger.memory_bytes *= 2;
	assert_ne!(base.fingerprint(), bigger.fingerprint());
	assert_eq!(base.env_list(), ["A=1", "OBSIDIAN_HOST_AGENT_TOKEN=one"]);
	assert_eq!(volume_name(7), "obsidian-acct-7");
}
