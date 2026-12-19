use figment::Jail;

use super::*;

const TOKEN: &str = "0123456789012345678901234567890123456789";

#[test]
#[expect(clippy::result_large_err, reason = "figment fixes the closure's error type")]
fn reads_the_file_then_the_environment() {
	Jail::expect_with(|jail| {
		jail.create_file(
			"host.toml",
			r#"
				domain = "Play.Example.com."
				tiers = "plans/tiers.toml"
				public_https_port = 8443

				[docker]
				image = "ghcr.io/drew-chase/obsidian-server-panel:0.4.0"
				port_pool = "31000-31099"

				[docker.env]
				OBSIDIAN_SMTP_HOST = "mail.example.com"

				[tls]
				mode = "self-signed"
			"#,
		)?;
		jail.set_env("OBSIDIAN_HOST_SERVICE_TOKEN", TOKEN);
		jail.set_env("OBSIDIAN_HOST_DOCKER__IMAGE", "panel:dev");
		jail.set_env("OBSIDIAN_HOST_LISTEN__BILLING", "10.0.0.5:7400");
		jail.set_env("OBSIDIAN_HOST_CLOUDFLARE__ZONE_ID", "00000000000000000000000000000000");
		jail.set_env("CF_API_TOKEN", "1234567890");
		let file = jail.directory().join("host.toml");
		let (config, path) = HostConfig::load(Some(&file)).unwrap();
		let settings = config.validate(&path).unwrap();
		assert_eq!(settings.domain.as_str(), "play.example.com");
		assert_eq!(settings.tiers_path, jail.directory().join("plans/tiers.toml"));
		let config = &settings.config;
		assert_eq!(config.service_token, TOKEN);
		assert_eq!(config.docker.image, "panel:dev");
		assert_eq!(config.docker.port_pool, PortPool { start: 31000, end: 31099 });
		assert_eq!(config.docker.env["OBSIDIAN_SMTP_HOST"], "mail.example.com");
		assert_eq!(config.listen.billing, "10.0.0.5:7400".parse().unwrap());
		assert_eq!(config.cloudflare.zone_id.as_deref(), Some("00000000000000000000000000000000"), "all-digit IDs stay text");
		assert_eq!(config.cloudflare.api_token.as_deref(), Some("1234567890"));
		assert_eq!(config.tls.mode, TlsMode::SelfSigned);
		let account = obsidian_hosting_api::AccountSlug::parse("drew").unwrap();
		assert_eq!(settings.panel_url(&account), "https://drew.play.example.com:8443");
		Ok(())
	});
}

#[test]
fn defaults_listen_on_the_public_ports() {
	let config = HostConfig::default();
	let ports: Vec<u16> = config.listen.minecraft.iter().chain(&config.listen.https).chain(&config.listen.http).map(SocketAddr::port).collect();
	assert_eq!(ports, [25565, 25565, 443, 443, 80, 80]);
	assert!(config.listen.billing.ip().is_loopback());
	assert_eq!(config.tls.acme_directory, LETS_ENCRYPT);
	assert_eq!(config.cloudflare.drift_interval_secs, 900);
	assert!(config.cloudflare.requests_per_5min < 1200);
}

fn valid() -> HostConfig {
	let mut config = HostConfig { domain: Some("example.com".to_owned()), service_token: TOKEN.to_owned(), ..HostConfig::default() };
	config.tls.mode = TlsMode::Manual;
	config
}

#[test]
fn refuses_unsafe_or_incomplete_settings() {
	let file = Path::new("/etc/obsidian-host/host.toml");
	assert!(valid().validate(file).is_ok());
	assert!(matches!(HostConfig { domain: None, ..valid() }.validate(file), Err(ConfigError::NoDomain)));
	assert!(matches!(HostConfig { domain: Some("localhost".to_owned()), ..valid() }.validate(file), Err(ConfigError::Domain(_))));
	assert!(matches!(HostConfig { service_token: "short".to_owned(), ..valid() }.validate(file), Err(ConfigError::ServiceToken)));

	let mut overlapping = valid();
	overlapping.docker.port_pool = PortPool { start: 7000, end: 7500 };
	assert!(matches!(overlapping.validate(file), Err(ConfigError::PortPool(_))));

	for (start, end, reserved) in [(1400, 1500, 1421), (2000, 2100, 2022), (25650, 25700, 25650)] {
		let mut inside = valid();
		inside.docker.port_pool = PortPool { start, end };
		assert!(matches!(inside.validate(file), Err(ConfigError::ReservedPort(_, port)) if port == reserved));
	}

	let mut tiny = valid();
	tiny.docker.subnet = "172.30.0.0/30".parse().unwrap();
	assert!(matches!(tiny.validate(file), Err(ConfigError::Subnet(_))));

	let mut acme = valid();
	acme.tls.mode = TlsMode::Acme;
	assert!(matches!(acme.clone().validate(file), Err(ConfigError::AcmeWithoutDns)));
	acme.cloudflare.api_token = Some("token".to_owned());
	assert!(matches!(acme.clone().validate(file), Err(ConfigError::NoZone)));
	acme.cloudflare.zone_id = Some("zone".to_owned());
	assert!(matches!(acme.clone().validate(file), Err(ConfigError::AcmeTerms)));
	acme.tls.acme_terms_agreed = true;
	assert!(acme.validate(file).is_ok());
}
