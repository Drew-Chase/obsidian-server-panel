//! The container engine behind accounts. [`DockerRuntime`] is the real one; tests use a fake.

mod docker;
mod spec;

use std::collections::HashMap;
use std::net::Ipv4Addr;

use async_trait::async_trait;
use ipnet::Ipv4Net;

pub use self::docker::DockerRuntime;
pub use self::spec::{CONTAINER_SFTP_PORT, ContainerSpec, EnvInputs, PortMapping, account_env, volume_name};

pub const LABEL_ACCOUNT: &str = "obsidian.host.account";
pub const LABEL_ACCOUNT_ID: &str = "obsidian.host.account-id";
pub const LABEL_FINGERPRINT: &str = "obsidian.host.fingerprint";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkInfo {
	pub gateway: Ipv4Addr,
	pub subnet: Ipv4Net,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerStatus {
	/// [`ContainerSpec::fingerprint`] of the spec it was created from, absent on containers the agent did not create.
	pub fingerprint: Option<String>,
	pub running: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
	#[error("Docker: {0}")]
	Docker(#[from] bollard::errors::Error),
	#[error("the network {name} {problem}")]
	Network { name: String, problem: String },
	#[error("could not pull {image}: {message}")]
	Pull { image: String, message: String },
	#[error("{0}")]
	Other(String),
}

/// Every call is safe to repeat: stopping a stopped container, or removing a missing one, succeeds.
#[async_trait]
pub trait ContainerRuntime: Send + Sync + 'static {
	/// Creates the hosting network when it is missing, and reports its gateway and subnet.
	async fn ensure_network(&self, name: &str, subnet: Ipv4Net) -> Result<NetworkInfo, RuntimeError>;
	async fn inspect(&self, name: &str) -> Result<Option<ContainerStatus>, RuntimeError>;
	/// Creates the container, its volume when missing, and pulls the image when it is not on the host.
	async fn create(&self, spec: &ContainerSpec) -> Result<(), RuntimeError>;
	async fn start(&self, name: &str) -> Result<(), RuntimeError>;
	async fn stop(&self, name: &str, timeout_secs: u32) -> Result<(), RuntimeError>;
	async fn remove(&self, name: &str) -> Result<(), RuntimeError>;
	async fn remove_volume(&self, name: &str) -> Result<(), RuntimeError>;
	/// Bytes used by each account volume, keyed by volume name.
	async fn volume_sizes(&self) -> Result<HashMap<String, u64>, RuntimeError>;
}

#[cfg(test)]
pub(crate) mod fake;
