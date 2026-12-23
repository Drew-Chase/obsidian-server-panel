//! Servers start confined to their own folder through `obsidian sandbox-exec` (see `obsidian-sandbox`). Only Linux has
//! Landlock; elsewhere, and with `OBSIDIAN_SANDBOX=off`, servers start as before.

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use obsidian_common::{InstanceId, Result};
use obsidian_runner::RunnerConfig;
use obsidian_sandbox::{SandboxSpec, ServerConfinement, Support};

use crate::manager::InstanceManager;
use crate::model::Instance;

const TMPDIR_ENV: &str = "TMPDIR";
/// Libraries such as JNA unpack native code under `~/.cache`, which the sandbox refuses.
const CACHE_ENV: &str = "XDG_CACHE_HOME";

impl InstanceManager {
	/// Confines the servers started from now on. The panel calls it unless `OBSIDIAN_SANDBOX=off`.
	pub fn enable_sandbox(&self) {
		self.sandbox.store(true, Ordering::Release);
	}

	pub fn sandbox_enabled(&self) -> bool {
		self.sandbox.load(Ordering::Acquire)
	}

	pub fn sandbox_applies(&self) -> bool {
		cfg!(target_os = "linux") && self.sandbox_enabled() && Support::current().filesystem()
	}

	/// Outside the server folder, so backups, quotas and the file browser never see it, and emptied at every start.
	pub(crate) fn server_tmp_dir(&self, id: InstanceId) -> PathBuf {
		self.paths.runners_dir.join(format!("{id}.tmp"))
	}

	/// Java writes its temporary files to `/tmp` by default, which the sandbox refuses.
	pub(crate) fn tmpdir_flag(&self, id: InstanceId) -> Option<String> {
		self.sandbox_applies().then(|| format!("-Djava.io.tmpdir={}", self.server_tmp_dir(id).display()))
	}

	/// Call it once every JVM argument is in place: the temporary folder goes last, so it wins over one in the server's
	/// own arguments, which the sandbox would refuse.
	pub(crate) async fn confine(&self, instance: &Instance, config: &mut RunnerConfig, java: bool) -> Result<()> {
		if !self.sandbox_applies() {
			return Ok(());
		}
		let tmp = self.server_tmp_dir(instance.id);
		match tokio::fs::remove_dir_all(&tmp).await {
			Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
			_ => tokio::fs::create_dir_all(&tmp).await?,
		}
		let spec = SandboxSpec::for_server(ServerConfinement {
			launcher: std::env::current_exe()?,
			server_dir: &instance.directory,
			tmp_dir: &tmp,
			java: java.then_some(config.java.as_path()),
			bind_tcp: self.listen_ports(instance).await?,
		})?;
		if java {
			config.jvm_args.extend(self.tmpdir_flag(instance.id));
		}
		config.env.insert(TMPDIR_ENV.into(), tmp.display().to_string());
		config.env.insert(CACHE_ENV.into(), tmp.display().to_string());
		config.sandbox = Some(spec);
		Ok(())
	}

	pub(crate) async fn remove_server_tmp_dir(&self, id: InstanceId) {
		let _ = tokio::fs::remove_dir_all(self.server_tmp_dir(id)).await;
	}

	/// Every TCP port allocated to the server: game, RCON, web maps and extra ports. UDP binds are never restricted.
	/// Web map and extra ports are recorded only when they are looked at, so they are looked at here first: a map
	/// installed or edited since, or an extra port whose clash has cleared, would otherwise be refused its port.
	async fn listen_ports(&self, instance: &Instance) -> Result<Vec<u16>> {
		if let Err(error) = self.maps(instance.id).await {
			tracing::warn!(%error, instance = instance.id, "could not read the web map settings before the start");
		}
		if let Err(error) = self.stored_extra_ports(instance.id).await {
			tracing::warn!(%error, instance = instance.id, "could not check the extra ports before the start");
		}
		let allocated: Vec<i64> = sqlx::query_scalar("SELECT port FROM port_allocations WHERE instance_id = ? AND protocol = 'tcp'")
			.bind(instance.id)
			.fetch_all(self.db.pool())
			.await?;
		let mut ports: Vec<u16> = allocated.into_iter().filter_map(|port| u16::try_from(port).ok()).collect();
		ports.push(instance.port);
		ports.extend(instance.rcon_port);
		Ok(ports)
	}
}
