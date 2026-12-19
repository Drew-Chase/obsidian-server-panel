use std::collections::HashMap;
use std::net::Ipv4Addr;

use async_trait::async_trait;
use bollard::Docker;
use bollard::errors::Error as DockerError;
use bollard::models::{
	ContainerCreateBody, EndpointIpamConfig, EndpointSettings, HostConfig, HostConfigLogConfig, Ipam, IpamConfig, Mount, MountType, NetworkCreateRequest,
	NetworkingConfig, PortBinding, RestartPolicy, RestartPolicyNameEnum, VolumeCreateRequest,
};
use bollard::query_parameters::{CreateContainerOptionsBuilder, CreateImageOptionsBuilder, DataUsageOptionsBuilder, RemoveContainerOptionsBuilder, StopContainerOptionsBuilder};
use futures_util::StreamExt;
use ipnet::Ipv4Net;

use super::{ContainerRuntime, ContainerSpec, ContainerStatus, LABEL_ACCOUNT_ID, LABEL_FINGERPRINT, NetworkInfo, RuntimeError};

const ICC_OPTION: &str = "com.docker.network.bridge.enable_icc";
const VOLUME_PREFIX: &str = "obsidian-acct-";
const LOG_MAX_SIZE: &str = "10m";
const LOG_MAX_FILES: &str = "3";

#[derive(Debug, Clone)]
pub struct DockerRuntime {
	docker: Docker,
}

impl DockerRuntime {
	/// Connects through `DOCKER_HOST` or the platform's default socket.
	pub fn connect() -> Result<Self, RuntimeError> {
		Ok(Self { docker: Docker::connect_with_defaults()? })
	}

	pub fn client(&self) -> &Docker {
		&self.docker
	}

	async fn pull(&self, image: &str) -> Result<(), RuntimeError> {
		let reference = with_tag(image);
		tracing::info!(image = reference, "pulling the panel image");
		let options = CreateImageOptionsBuilder::new().from_image(&reference).build();
		let mut progress = self.docker.create_image(Some(options), None, None);
		while let Some(step) = progress.next().await {
			let step = step?;
			if let Some(error) = step.error_detail.and_then(|detail| detail.message) {
				return Err(RuntimeError::Pull { image: reference, message: error });
			}
		}
		Ok(())
	}
}

/// Without a tag the engine would pull every tag of the repository.
fn with_tag(image: &str) -> String {
	let name = image.rsplit('/').next().unwrap_or(image);
	if name.contains(':') || name.contains('@') { image.to_owned() } else { format!("{image}:latest") }
}

fn is_status(error: &DockerError, status: u16) -> bool {
	matches!(error, DockerError::DockerResponseServerError { status_code, .. } if *status_code == status)
}

fn ignore_missing(result: Result<(), DockerError>) -> Result<(), RuntimeError> {
	match result {
		Err(error) if is_status(&error, 404) => Ok(()),
		other => Ok(other?),
	}
}

#[async_trait]
impl ContainerRuntime for DockerRuntime {
	async fn ensure_network(&self, name: &str, subnet: Ipv4Net) -> Result<NetworkInfo, RuntimeError> {
		let network = match self.docker.inspect_network(name, None).await {
			Ok(network) => network,
			Err(error) if is_status(&error, 404) => {
				let gateway = subnet.hosts().next().ok_or_else(|| RuntimeError::Network { name: name.to_owned(), problem: format!("subnet {subnet} has no addresses") })?;
				let request = NetworkCreateRequest {
					name: name.to_owned(),
					driver: Some("bridge".to_owned()),
					ipam: Some(Ipam {
						config: Some(vec![IpamConfig { subnet: Some(subnet.to_string()), gateway: Some(gateway.to_string()), ..Default::default() }]),
						..Default::default()
					}),
					options: Some(HashMap::from([(ICC_OPTION.to_owned(), "false".to_owned())])),
					labels: Some(HashMap::from([("obsidian.host".to_owned(), "network".to_owned())])),
					..Default::default()
				};
				self.docker.create_network(request).await?;
				tracing::info!(network = name, %subnet, "created the hosting network");
				self.docker.inspect_network(name, None).await?
			}
			Err(error) => return Err(error.into()),
		};
		if network.options.as_ref().and_then(|options| options.get(ICC_OPTION)).map(String::as_str) != Some("false") {
			tracing::warn!(network = name, "the hosting network lets containers reach each other; recreate it with {ICC_OPTION}=false");
		}
		let problem = |problem: &str| RuntimeError::Network { name: name.to_owned(), problem: problem.to_owned() };
		let config = network
			.ipam
			.and_then(|ipam| ipam.config)
			.unwrap_or_default()
			.into_iter()
			.find_map(|config| Some((config.subnet?.parse::<Ipv4Net>().ok()?, config.gateway)))
			.ok_or_else(|| problem("has no IPv4 subnet of its own; recreate it with a subnet so containers can keep fixed addresses"))?;
		let (subnet, gateway) = config;
		let gateway = match gateway {
			Some(gateway) => gateway.parse::<Ipv4Addr>().map_err(|_| problem("has a gateway that is not an IPv4 address"))?,
			None => subnet.hosts().next().ok_or_else(|| problem("has an empty subnet"))?,
		};
		Ok(NetworkInfo { gateway, subnet })
	}

	async fn inspect(&self, name: &str) -> Result<Option<ContainerStatus>, RuntimeError> {
		match self.docker.inspect_container(name, None).await {
			Ok(container) => Ok(Some(ContainerStatus {
				fingerprint: container.config.and_then(|config| config.labels).and_then(|mut labels| labels.remove(LABEL_FINGERPRINT)),
				running: container.state.and_then(|state| state.running).unwrap_or(false),
			})),
			Err(error) if is_status(&error, 404) => Ok(None),
			Err(error) => Err(error.into()),
		}
	}

	async fn create(&self, spec: &ContainerSpec) -> Result<(), RuntimeError> {
		let account_id = spec.labels.get(LABEL_ACCOUNT_ID).cloned().unwrap_or_default();
		self.docker
			.create_volume(VolumeCreateRequest {
				name: Some(spec.volume.clone()),
				labels: Some(HashMap::from([(LABEL_ACCOUNT_ID.to_owned(), account_id)])),
				..Default::default()
			})
			.await?;
		let body = container_body(spec);
		let options = || CreateContainerOptionsBuilder::new().name(&spec.name).build();
		match self.docker.create_container(Some(options()), body.clone()).await {
			Ok(_) => Ok(()),
			Err(error) if is_status(&error, 404) => {
				self.pull(&spec.image).await?;
				self.docker.create_container(Some(options()), body).await?;
				Ok(())
			}
			Err(error) => Err(error.into()),
		}
	}

	async fn start(&self, name: &str) -> Result<(), RuntimeError> {
		self.docker.start_container(name, None).await?;
		Ok(())
	}

	async fn stop(&self, name: &str, timeout_secs: u32) -> Result<(), RuntimeError> {
		let timeout = i32::try_from(timeout_secs).unwrap_or(i32::MAX);
		ignore_missing(self.docker.stop_container(name, Some(StopContainerOptionsBuilder::new().t(timeout).build())).await.map(drop))
	}

	async fn remove(&self, name: &str) -> Result<(), RuntimeError> {
		ignore_missing(self.docker.remove_container(name, Some(RemoveContainerOptionsBuilder::new().force(true).build())).await)
	}

	async fn remove_volume(&self, name: &str) -> Result<(), RuntimeError> {
		ignore_missing(self.docker.remove_volume(name, None::<bollard::query_parameters::RemoveVolumeOptions>).await)
	}

	async fn volume_sizes(&self) -> Result<HashMap<String, u64>, RuntimeError> {
		let options = DataUsageOptionsBuilder::new()._type(vec!["volume".to_owned()]).verbose(true).build();
		let usage = self.docker.df(Some(options)).await?;
		let items = usage.volume_usage.and_then(|volumes| volumes.items).unwrap_or_default();
		Ok(items
			.iter()
			.filter_map(|item| {
				let name = item.get("Name")?.as_str()?;
				let size = item.get("UsageData")?.get("Size")?.as_i64()?;
				(name.starts_with(VOLUME_PREFIX) && size >= 0).then(|| (name.to_owned(), size.unsigned_abs()))
			})
			.collect())
	}
}

fn container_body(spec: &ContainerSpec) -> ContainerCreateBody {
	let mut exposed = Vec::new();
	let mut bindings = HashMap::new();
	for mapping in &spec.ports {
		for (enabled, protocol) in [(mapping.tcp, "tcp"), (mapping.udp, "udp")] {
			if !enabled {
				continue;
			}
			let key = format!("{}/{protocol}", mapping.container);
			exposed.push(key.clone());
			let binding = PortBinding { host_ip: Some(spec.publish_ip.clone()), host_port: Some(mapping.host.to_string()) };
			bindings.insert(key, Some(vec![binding]));
		}
	}
	let mut labels: HashMap<String, String> = spec.labels.clone().into_iter().collect();
	labels.insert(LABEL_FINGERPRINT.to_owned(), spec.fingerprint());
	let host_config = HostConfig {
		memory: Some(spec.memory_bytes),
		memory_swap: Some(spec.memory_bytes),
		nano_cpus: Some(spec.nano_cpus),
		pids_limit: Some(spec.pids_limit),
		mounts: Some(vec![Mount { target: Some("/data".to_owned()), source: Some(spec.volume.clone()), typ: Some(MountType::VOLUME), ..Default::default() }]),
		network_mode: Some(spec.network.clone()),
		port_bindings: Some(bindings),
		restart_policy: Some(RestartPolicy { name: Some(RestartPolicyNameEnum::UNLESS_STOPPED), maximum_retry_count: None }),
		cap_drop: Some(vec!["ALL".to_owned()]),
		security_opt: Some(vec!["no-new-privileges:true".to_owned()]),
		log_config: Some(HostConfigLogConfig {
			typ: Some("json-file".to_owned()),
			config: Some(HashMap::from([("max-size".to_owned(), LOG_MAX_SIZE.to_owned()), ("max-file".to_owned(), LOG_MAX_FILES.to_owned())])),
		}),
		..Default::default()
	};
	let endpoint = EndpointSettings { ipam_config: Some(EndpointIpamConfig { ipv4_address: Some(spec.ip.to_string()), ..Default::default() }), ..Default::default() };
	ContainerCreateBody {
		image: Some(spec.image.clone()),
		env: Some(spec.env_list()),
		labels: Some(labels),
		exposed_ports: Some(exposed),
		stop_timeout: Some(i64::from(spec.stop_timeout_secs)),
		host_config: Some(host_config),
		networking_config: Some(NetworkingConfig { endpoints_config: Some(HashMap::from([(spec.network.clone(), endpoint)])) }),
		..Default::default()
	}
}

#[cfg(test)]
#[path = "docker_tests.rs"]
mod tests;
