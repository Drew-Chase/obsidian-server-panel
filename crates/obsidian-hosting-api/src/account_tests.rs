use serde_json::json;

use super::*;

fn limits() -> AccountLimits {
	AccountLimits { memory_mb: 4096, cpu_millicores: 2000, disk_gb: 40, published_ports: 4 }
}

fn extra(port: u16, protocol: PortProtocol) -> PublishedPort {
	PublishedPort { port, protocol, purpose: PortPurpose::Extra }
}

#[test]
fn validates_limits() {
	assert_eq!(limits().validate(), Ok(()));
	assert_eq!(AccountLimits { memory_mb: 0, ..limits() }.validate(), Err(LimitsError::NoMemory));
	assert_eq!(AccountLimits { cpu_millicores: 0, ..limits() }.validate(), Err(LimitsError::NoCpu));
	assert_eq!(AccountLimits { disk_gb: 0, ..limits() }.validate(), Err(LimitsError::NoDisk));
	assert_eq!(AccountLimits { published_ports: 0, ..limits() }.validate(), Ok(()));
	assert_eq!(
		AccountLimits { published_ports: MAX_PUBLISHED_PORTS + 1, ..limits() }.validate(),
		Err(LimitsError::TooManyPorts)
	);
}

#[test]
fn container_gets_headroom_above_the_heap_budget() {
	assert_eq!(limits().container_memory_mb(), 4096 + 1024 + 512);
	assert_eq!(AccountLimits { memory_mb: u32::MAX, ..limits() }.container_memory_mb(), u32::MAX);
	assert_eq!(limits().nano_cpus(), 2_000_000_000);
}

#[test]
fn tier_flattens_its_limits() {
	let tier = Tier { id: "small".into(), name: "Small".into(), limits: limits() };
	let expected = json!({
		"id": "small",
		"name": "Small",
		"memory_mb": 4096,
		"cpu_millicores": 2000,
		"disk_gb": 40,
		"published_ports": 4,
	});
	assert_eq!(serde_json::to_value(&tier).unwrap(), expected);
	assert_eq!(serde_json::from_value::<Tier>(expected).unwrap(), tier);
}

#[test]
fn account_spec_redacts_the_password() {
	let spec: AccountSpec = serde_json::from_value(json!({
		"slug": "drew",
		"tier": "small",
		"admin": { "username": "drew", "email": "drew@example.com", "password": "hunter2-secret" },
	}))
	.unwrap();
	assert_eq!(spec.admin.password, "hunter2-secret");
	let debug = format!("{spec:?}");
	assert!(!debug.contains("hunter2-secret"));
	assert!(debug.contains("<redacted>"));
}

#[test]
fn account_info_tolerates_unknown_purposes() {
	let info: AccountInfo = serde_json::from_value(json!({
		"account": "drew",
		"domain": "example.com",
		"tier": "small",
		"limits": { "memory_mb": 4096, "cpu_millicores": 2000, "disk_gb": 40, "published_ports": 2 },
		"published_ports": [
			{ "port": 30000, "protocol": "tcp", "purpose": "sftp" },
			{ "port": 30001, "protocol": "both", "purpose": "extra" },
			{ "port": 30002, "protocol": "udp", "purpose": "metrics" },
		],
	}))
	.unwrap();
	let purposes: Vec<_> = info.published_ports.iter().map(|port| port.purpose).collect();
	assert_eq!(purposes, [PortPurpose::Sftp, PortPurpose::Extra, PortPurpose::Unknown]);
}

#[test]
fn protocol_covers_tcp_and_udp() {
	assert!(PortProtocol::Tcp.tcp() && !PortProtocol::Tcp.udp());
	assert!(!PortProtocol::Udp.tcp() && PortProtocol::Udp.udp());
	assert!(PortProtocol::Both.tcp() && PortProtocol::Both.udp());
}

#[test]
fn parses_the_port_list() {
	assert_eq!(
		parse_port_list("30001, 30002/udp,30003/TCP ,30004/both,").unwrap(),
		vec![
			extra(30001, PortProtocol::Both),
			extra(30002, PortProtocol::Udp),
			extra(30003, PortProtocol::Tcp),
			extra(30004, PortProtocol::Both),
		]
	);
	assert_eq!(parse_port_list("").unwrap(), Vec::new());
	assert_eq!(parse_port_list(" , ").unwrap(), Vec::new());
}

#[test]
fn rejects_bad_port_lists() {
	for bad in ["0", "65536", "abc", "30001/sctp", "30001/", "/udp", "-1"] {
		assert_eq!(parse_port_list(bad), Err(PortListError::Invalid(bad.to_owned())), "{bad}");
	}
	assert_eq!(parse_port_list("30001/tcp,30001/udp"), Err(PortListError::Duplicate(30001)));
}

#[test]
fn port_list_round_trips_without_sftp() {
	let ports = vec![
		extra(30001, PortProtocol::Both),
		PublishedPort { port: 30000, protocol: PortProtocol::Tcp, purpose: PortPurpose::Sftp },
		extra(30002, PortProtocol::Udp),
	];
	let formatted = format_port_list(&ports);
	assert_eq!(formatted, "30001/both,30002/udp");
	assert_eq!(parse_port_list(&formatted).unwrap(), vec![ports[0], ports[2]]);
}
