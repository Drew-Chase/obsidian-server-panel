use std::collections::BTreeMap;
use std::time::Duration;

use bollard::exec::{CreateExecOptions, StartExecResults};

use super::*;
use crate::runtime::PortMapping;

#[test]
fn images_always_carry_a_tag() {
	assert_eq!(with_tag("ghcr.io/drew-chase/obsidian-server-panel"), "ghcr.io/drew-chase/obsidian-server-panel:latest");
	assert_eq!(with_tag("ghcr.io/drew-chase/obsidian-server-panel:0.4.0"), "ghcr.io/drew-chase/obsidian-server-panel:0.4.0");
	assert_eq!(with_tag("localhost:5000/panel"), "localhost:5000/panel:latest");
	assert_eq!(with_tag("panel@sha256:abc"), "panel@sha256:abc");
}

#[test]
fn the_body_publishes_tcp_and_udp_and_limits_the_container() {
	let spec = ContainerSpec {
		name: "acct-drew".to_owned(),
		image: "panel:dev".to_owned(),
		volume: "obsidian-acct-1".to_owned(),
		network: "obsidian-hosting".to_owned(),
		ip: Ipv4Addr::new(172, 30, 0, 2),
		memory_bytes: 1 << 30,
		nano_cpus: 2_000_000_000,
		pids_limit: 4096,
		stop_timeout_secs: 120,
		publish_ip: String::new(),
		ports: vec![PortMapping { host: 30000, container: 2022, tcp: true, udp: false }, PortMapping { host: 30001, container: 30001, tcp: true, udp: true }],
		env: BTreeMap::new(),
		secret_env: BTreeMap::new(),
		labels: BTreeMap::new(),
	};
	let body = container_body(&spec);
	let mut exposed = body.exposed_ports.clone().unwrap();
	exposed.sort();
	assert_eq!(exposed, ["2022/tcp", "30001/tcp", "30001/udp"]);
	let host = body.host_config.unwrap();
	assert_eq!(host.memory, host.memory_swap, "no swap");
	assert_eq!(host.port_bindings.unwrap()["2022/tcp"].as_ref().unwrap()[0].host_port.as_deref(), Some("30000"));
	assert_eq!(host.cap_drop.unwrap(), ["ALL"]);
	assert_eq!(body.labels.unwrap()[LABEL_FINGERPRINT], spec.fingerprint());
	let endpoint = &body.networking_config.unwrap().endpoints_config.unwrap()["obsidian-hosting"];
	assert_eq!(endpoint.ipam_config.as_ref().unwrap().ipv4_address.as_deref(), Some("172.30.0.2"));
}

const TEST_NETWORK: &str = "obsidian-host-test";
const TEST_IMAGE: &str = "busybox:latest";

async fn exec_status(docker: &bollard::Docker, container: &str, command: &[String]) -> i64 {
	let exec = docker
		.create_exec(container, CreateExecOptions { cmd: Some(command.to_vec()), attach_stdout: Some(true), ..Default::default() })
		.await
		.unwrap();
	if let StartExecResults::Attached { mut output, .. } = docker.start_exec(&exec.id, None).await.unwrap() {
		while output.next().await.is_some() {}
	}
	docker.inspect_exec(&exec.id).await.unwrap().exit_code.unwrap()
}

/// Needs Docker and `busybox:latest` already on the host (`docker pull busybox`). Run with
/// `cargo test -p obsidian-host -- --ignored docker`.
#[tokio::test]
#[ignore = "needs a Docker daemon and the busybox image"]
async fn docker_network_isolates_accounts_but_not_the_host() {
	let runtime = DockerRuntime::connect().unwrap();
	let docker = runtime.client().clone();
	let subnet: Ipv4Net = "172.31.250.0/24".parse().unwrap();
	let network = runtime.ensure_network(TEST_NETWORK, subnet).await.unwrap();
	assert_eq!(runtime.ensure_network(TEST_NETWORK, subnet).await.unwrap(), network, "ensuring twice is harmless");
	let mut names = Vec::new();
	for (index, ip) in [(1u8, Ipv4Addr::new(172, 31, 250, 10)), (2, Ipv4Addr::new(172, 31, 250, 11))] {
		let spec = ContainerSpec {
			name: format!("obsidian-host-test-{index}"),
			image: TEST_IMAGE.to_owned(),
			volume: format!("obsidian-acct-test-{index}"),
			network: TEST_NETWORK.to_owned(),
			ip,
			memory_bytes: 64 << 20,
			nano_cpus: 500_000_000,
			pids_limit: 64,
			stop_timeout_secs: 1,
			publish_ip: String::new(),
			ports: Vec::new(),
			env: BTreeMap::new(),
			secret_env: BTreeMap::new(),
			labels: BTreeMap::new(),
		};
		runtime.remove(&spec.name).await.unwrap();
		let mut body = container_body(&spec);
		body.cmd = Some(vec!["sh".to_owned(), "-c".to_owned(), "mkdir -p /tmp/www && echo ok > /tmp/www/index.html && exec httpd -f -p 8080 -h /tmp/www".to_owned()]);
		docker.create_volume(bollard::models::VolumeCreateRequest { name: Some(spec.volume.clone()), ..Default::default() }).await.unwrap();
		docker.create_container(Some(CreateContainerOptionsBuilder::new().name(&spec.name).build()), body).await.unwrap();
		runtime.start(&spec.name).await.unwrap();
		runtime.start(&spec.name).await.unwrap();
		assert!(runtime.inspect(&spec.name).await.unwrap().unwrap().running);
		names.push((spec.name, spec.volume, ip));
	}
	tokio::time::sleep(Duration::from_secs(1)).await;

	let from_host = tokio::time::timeout(Duration::from_secs(3), tokio::net::TcpStream::connect((names[1].2, 8080))).await;
	assert!(matches!(from_host, Ok(Ok(_))), "the host reaches an account container");
	let fetch = |ip: String| vec!["wget".to_owned(), "-q".to_owned(), "-T".to_owned(), "2".to_owned(), "-O".to_owned(), "/dev/null".to_owned(), format!("http://{ip}:8080/")];
	let own = exec_status(&docker, &names[0].0, &fetch("127.0.0.1".to_owned())).await;
	assert_eq!(own, 0, "the probe itself works");
	let across = exec_status(&docker, &names[0].0, &fetch(names[1].2.to_string())).await;
	assert_ne!(across, 0, "one account container cannot reach another");

	for (name, volume, _) in names {
		runtime.stop(&name, 1).await.unwrap();
		runtime.remove(&name).await.unwrap();
		runtime.remove(&name).await.unwrap();
		runtime.remove_volume(&volume).await.unwrap();
		runtime.remove_volume(&volume).await.unwrap();
	}
	docker.remove_network(TEST_NETWORK).await.unwrap();
}
