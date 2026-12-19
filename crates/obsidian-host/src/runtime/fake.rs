use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::sync::Mutex;

use async_trait::async_trait;
use ipnet::Ipv4Net;

use super::{ContainerRuntime, ContainerSpec, ContainerStatus, NetworkInfo, RuntimeError};

#[derive(Debug, Clone)]
pub(crate) struct FakeContainer {
	pub spec: ContainerSpec,
	pub running: bool,
}

/// An in-memory engine that records every call.
#[derive(Default)]
pub(crate) struct FakeRuntime {
	pub containers: Mutex<BTreeMap<String, FakeContainer>>,
	pub volumes: Mutex<BTreeMap<String, u64>>,
	pub calls: Mutex<Vec<String>>,
	pub fail_create: Mutex<bool>,
}

impl FakeRuntime {
	pub fn container(&self, name: &str) -> Option<FakeContainer> {
		self.containers.lock().unwrap().get(name).cloned()
	}

	pub fn names(&self) -> Vec<String> {
		self.containers.lock().unwrap().keys().cloned().collect()
	}

	pub fn take_calls(&self) -> Vec<String> {
		std::mem::take(&mut *self.calls.lock().unwrap())
	}

	fn record(&self, call: String) {
		self.calls.lock().unwrap().push(call);
	}
}

#[async_trait]
impl ContainerRuntime for FakeRuntime {
	async fn ensure_network(&self, _name: &str, subnet: Ipv4Net) -> Result<NetworkInfo, RuntimeError> {
		Ok(NetworkInfo { gateway: subnet.hosts().next().unwrap_or(Ipv4Addr::UNSPECIFIED), subnet })
	}

	async fn inspect(&self, name: &str) -> Result<Option<ContainerStatus>, RuntimeError> {
		Ok(self.container(name).map(|container| ContainerStatus { fingerprint: Some(container.spec.fingerprint()), running: container.running }))
	}

	async fn create(&self, spec: &ContainerSpec) -> Result<(), RuntimeError> {
		self.record(format!("create {}", spec.name));
		if *self.fail_create.lock().unwrap() {
			return Err(RuntimeError::Other("create failed".to_owned()));
		}
		let mut containers = self.containers.lock().unwrap();
		if containers.contains_key(&spec.name) {
			return Err(RuntimeError::Other(format!("{} exists", spec.name)));
		}
		containers.insert(spec.name.clone(), FakeContainer { spec: spec.clone(), running: false });
		self.volumes.lock().unwrap().entry(spec.volume.clone()).or_insert(0);
		Ok(())
	}

	async fn start(&self, name: &str) -> Result<(), RuntimeError> {
		self.record(format!("start {name}"));
		let mut containers = self.containers.lock().unwrap();
		let container = containers.get_mut(name).ok_or_else(|| RuntimeError::Other(format!("no container {name}")))?;
		container.running = true;
		Ok(())
	}

	async fn stop(&self, name: &str, _timeout_secs: u32) -> Result<(), RuntimeError> {
		self.record(format!("stop {name}"));
		if let Some(container) = self.containers.lock().unwrap().get_mut(name) {
			container.running = false;
		}
		Ok(())
	}

	async fn remove(&self, name: &str) -> Result<(), RuntimeError> {
		self.record(format!("remove {name}"));
		self.containers.lock().unwrap().remove(name);
		Ok(())
	}

	async fn remove_volume(&self, name: &str) -> Result<(), RuntimeError> {
		self.record(format!("remove-volume {name}"));
		self.volumes.lock().unwrap().remove(name);
		Ok(())
	}

	async fn volume_sizes(&self) -> Result<HashMap<String, u64>, RuntimeError> {
		Ok(self.volumes.lock().unwrap().iter().map(|(name, size)| (name.clone(), *size)).collect())
	}
}
