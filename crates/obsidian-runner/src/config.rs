use std::collections::BTreeMap;
use std::path::PathBuf;

use obsidian_common::{InstanceId, Paths, Result};
use obsidian_sandbox::SandboxSpec;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerConfig {
	pub java: PathBuf,
	pub jvm_args: Vec<String>,
	pub args: Vec<String>,
	pub cwd: PathBuf,
	pub env: BTreeMap<String, String>,
	#[serde(default)]
	pub console: ConsoleProfile,
	/// Starts the server through `sandbox-exec` on Linux. Ignored elsewhere.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub sandbox: Option<SandboxSpec>,
}

/// How the server says it is ready and how it is asked to stop. Game servers print "Done (" and take `stop`; proxies differ.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleProfile {
	pub ready_markers: Vec<String>,
	pub stop_command: String,
}

impl Default for ConsoleProfile {
	fn default() -> Self {
		Self { ready_markers: vec!["Done (".into()], stop_command: "stop".into() }
	}
}

impl RunnerConfig {
	pub fn path(paths: &Paths, id: InstanceId) -> PathBuf {
		paths.runners_dir.join(format!("{id}.json"))
	}

	pub async fn save(&self, paths: &Paths, id: InstanceId) -> Result<()> {
		let bytes = serde_json::to_vec_pretty(self)?;
		tokio::fs::write(Self::path(paths, id), bytes).await?;
		Ok(())
	}

	pub async fn load(paths: &Paths, id: InstanceId) -> Result<Self> {
		let bytes = tokio::fs::read(Self::path(paths, id)).await?;
		Ok(serde_json::from_slice(&bytes)?)
	}

	pub fn confinement(&self) -> Option<&SandboxSpec> {
		self.sandbox.as_ref().filter(|_| cfg!(target_os = "linux"))
	}
}
