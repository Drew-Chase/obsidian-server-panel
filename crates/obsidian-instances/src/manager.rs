use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use obsidian_common::{CommonError, EventBus, InstanceId, Loader, Paths, Result, TaskHandle, TaskRegistry, UserId};
use obsidian_db::Db;
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::{Protocol, UpnpManager};
use tokio::sync::broadcast;

use crate::hooks::{CrashHook, DeleteHook, PreStartHook, WakeHook};
use crate::hosting::{Hosting, RouteSync};
use crate::limits::{Counted, HeapRequest};
use crate::install::InstallOutcome;
use crate::live::{ConsoleFilter, ConsoleLine, Live};
use crate::operation::{Operation, OperationLock, Operations};
use crate::ports::{self, Owner, PortPins, PortUse};
use crate::power::Restarts;
use crate::settings::UPNP_DEFAULT_KEY;
use crate::sleep::Sleepers;
use crate::slugs;
use crate::software::{ensure_installable, software_change};
use crate::mojang::Mojang;
use crate::model::{CreateInstance, Instance, SoftwareState, UpdateInstance};
use crate::store::{self, instance_select};

const DEFAULT_MEMORY_MIN_MB: u32 = 1024;
const DEFAULT_MEMORY_MAX_MB: u32 = 2048;
const MAX_NAME_CHARS: usize = 64;
const CONSOLE_TAP_CAPACITY: usize = 4096;
const DISCARD_WAIT: Duration = Duration::from_secs(30);
const DISCARD_POLL: Duration = Duration::from_millis(50);

pub type ReplayFilter = Box<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct InstanceManager {
	pub(crate) db: Db,
	pub(crate) paths: Paths,
	pub(crate) bus: EventBus,
	pub(crate) tasks: TaskRegistry,
	pub(crate) java: Arc<JavaManager>,
	pub(crate) upnp: Arc<UpnpManager>,
	pub(crate) metrics: MetricsStore,
	pub(crate) live: Arc<Mutex<HashMap<InstanceId, Live>>>,
	pub(crate) installing: Arc<Mutex<HashMap<InstanceId, Option<TaskHandle>>>>,
	pub(crate) operations: Operations,
	pub(crate) monitor: Arc<AtomicBool>,
	pub(crate) sandbox: Arc<AtomicBool>,
	pub(crate) restarts: Restarts,
	pub(crate) pre_start: Arc<OnceLock<Arc<dyn PreStartHook>>>,
	pub(crate) on_crash: Arc<OnceLock<Arc<dyn CrashHook>>>,
	pub(crate) on_delete: Arc<OnceLock<Arc<dyn DeleteHook>>>,
	pub(crate) on_wake: Arc<OnceLock<Arc<dyn WakeHook>>>,
	pub(crate) console_tap: broadcast::Sender<ConsoleLine>,
	pub(crate) replay_filter: Arc<OnceLock<ReplayFilter>>,
	pub(crate) mojang: Arc<Mojang>,
	pub(crate) port_pins: Arc<PortPins>,
	pub(crate) sleepers: Sleepers,
	pub(crate) hosting: Arc<OnceLock<Hosting>>,
	pub(crate) memory_limit: Arc<OnceLock<u32>>,
	/// Held from a start's memory check until the server counts as running, so two starts cannot both fit the same room.
	pub(crate) heap_gate: Arc<tokio::sync::Mutex<()>>,
	pub(crate) route_sync: RouteSync,
	pub(crate) timezone: Arc<std::sync::RwLock<Option<String>>>,
}

impl InstanceManager {
	pub fn new(
		db: Db,
		paths: Paths,
		bus: EventBus,
		tasks: TaskRegistry,
		java: Arc<JavaManager>,
		upnp: Arc<UpnpManager>,
		metrics: MetricsStore,
	) -> Self {
		Self {
			db,
			paths,
			bus,
			tasks,
			java,
			upnp,
			metrics,
			live: Arc::default(),
			installing: Arc::default(),
			operations: Arc::default(),
			monitor: Arc::new(AtomicBool::new(false)),
			sandbox: Arc::new(AtomicBool::new(false)),
			restarts: Restarts::default(),
			pre_start: Arc::default(),
			on_crash: Arc::default(),
			on_delete: Arc::default(),
			on_wake: Arc::default(),
			console_tap: broadcast::channel(CONSOLE_TAP_CAPACITY).0,
			replay_filter: Arc::new(OnceLock::new()),
			mojang: Arc::default(),
			port_pins: Arc::default(),
			sleepers: Sleepers::default(),
			hosting: Arc::default(),
			memory_limit: Arc::default(),
			heap_gate: Arc::default(),
			route_sync: RouteSync::default(),
			timezone: Arc::default(),
		}
	}

	pub fn set_pre_start_hook(&self, hook: Arc<dyn PreStartHook>) {
		let _ = self.pre_start.set(hook);
	}

	pub fn set_crash_hook(&self, hook: Arc<dyn CrashHook>) {
		let _ = self.on_crash.set(hook);
	}

	pub fn set_delete_hook(&self, hook: Arc<dyn DeleteHook>) {
		let _ = self.on_delete.set(hook);
	}

	pub fn set_wake_hook(&self, hook: Arc<dyn WakeHook>) {
		let _ = self.on_wake.set(hook);
	}

	/// Every console line of every instance, before filtering. Lines arrive in the order the server printed them.
	pub fn console_lines(&self) -> broadcast::Receiver<ConsoleLine> {
		self.console_tap.subscribe()
	}

	pub fn set_replay_filter(&self, hides: impl Fn(&str) -> bool + Send + Sync + 'static) {
		let _ = self.replay_filter.set(Box::new(hides));
	}

	/// Keeps the lines `filter` matches out of the console tab and its topic. They still reach [`Self::console_lines`].
	pub fn set_console_filter(&self, id: InstanceId, filter: Option<ConsoleFilter>) {
		self.live().entry(id).or_default().console_filter = filter;
	}

	pub async fn create(&self, request: CreateInstance, owner: UserId) -> Result<Instance> {
		let name = validate_name(&request.name)?;
		if request.mc_version.trim().is_empty() {
			return Err(CommonError::Invalid("a Minecraft version is required".into()));
		}
		if !request.accept_eula {
			return Err(CommonError::Invalid("the Minecraft EULA must be accepted to create a server".into()));
		}
		let bedrock = request.loader.is_bedrock();
		if bedrock && !obsidian_loaders::bedrock_supported() {
			return Err(CommonError::NotImplemented(obsidian_loaders::BEDROCK_UNSUPPORTED_HOST.into()));
		}
		if !request.imported {
			ensure_installable(request.loader, request.mc_version.trim())?;
		}
		self.ensure_quota(owner).await?;
		self.refuse_upnp(request.upnp_enabled)?;
		if let Some(port) = request.port {
			ports::validate(port)?;
			self.check_game_port(owner, port, bedrock).await?;
			self.check_requested_port(port, None).await?;
			if bedrock {
				self.check_requested_port_on(port, Protocol::Udp, None, true).await?;
			}
		}
		if let Some(slug) = request.slug.as_deref().filter(|slug| !slug.trim().is_empty()) {
			self.check_slug(slug, None).await?;
		}
		let memory_max = self.heap_ceiling(owner).await?.map_or(DEFAULT_MEMORY_MAX_MB, |ceiling| ceiling.min(DEFAULT_MEMORY_MAX_MB));
		let memory_min = DEFAULT_MEMORY_MIN_MB.min(memory_max);
		if let Some(runtime) = request.java_runtime_id {
			self.ensure_java(runtime).await?;
		}
		let java_component = request.java_component.as_deref().map(str::trim).filter(|component| !component.is_empty());
		if let Some(component) = java_component.filter(|component| !obsidian_java::is_component(component)) {
			return Err(CommonError::Invalid(format!("unknown java component '{component}'")));
		}
		let upnp_enabled = match request.upnp_enabled {
			_ if self.is_hosted() => false,
			Some(enabled) => enabled,
			None => self.upnp_default().await?,
		};

		let mut attempt = 0;
		let id = loop {
			attempt += 1;
			let port = match request.port {
				Some(port) => port,
				None if bedrock => self.next_bedrock_port(owner).await?,
				None => self.next_free_port(owner).await?,
			};
			let rcon_port = if bedrock { None } else { Some(self.next_rcon_port().await?) };
			let mut tx = self.db.pool().begin_with(ports::BEGIN_WRITE).await?;
			let slug = slugs::for_new(&mut tx, request.slug.as_deref(), &name).await?;
			let id: i64 = sqlx::query_scalar(
				"INSERT INTO instances (owner_id, name, slug, loader, mc_version, loader_version, java_runtime_id, java_component, jvm_args, \
				 memory_min, memory_max, port, upnp_enabled, imported, crash_restart, directory) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1, '') RETURNING id",
			)
			.bind(owner)
			.bind(&name)
			.bind(slug.as_str())
			.bind(request.loader.to_string())
			.bind(request.mc_version.trim())
			.bind(request.loader_version.as_deref().filter(|v| !v.is_empty()))
			.bind(request.java_runtime_id.filter(|_| !bedrock))
			.bind(java_component.filter(|_| request.java_runtime_id.is_none() && !bedrock))
			.bind(String::new())
			.bind(i64::from(memory_min))
			.bind(i64::from(memory_max))
			.bind(i64::from(port))
			.bind(upnp_enabled)
			.bind(request.imported)
			.fetch_one(&mut *tx)
			.await?;
			match ports::claim_new(&mut tx, id, port, rcon_port, bedrock).await? {
				Ok(()) => {
					sqlx::query(
						"UPDATE instances SET directory = ?, rcon_port = ?, minecraft_args = CASE WHEN ? THEN '' ELSE minecraft_args END WHERE id = ?",
					)
					.bind(self.paths.instance_dir(id).to_string_lossy())
					.bind(rcon_port.map(i64::from))
					.bind(request.loader.is_proxy() || bedrock)
					.bind(id)
					.execute(&mut *tx)
					.await?;
					tx.commit().await?;
					break id;
				}
				Err((taken, holder)) if request.port == Some(taken) || attempt == ports::ALLOCATION_ATTEMPTS => {
					return Err(ports::conflict(taken, holder, None));
				}
				Err(_) => continue,
			}
		};
		let directory = self.paths.instance_dir(id);
		tokio::fs::create_dir_all(&directory).await?;
		let instance = self.get(id).await?;
		if request.loader != Loader::Custom && !request.imported && !request.defer_install {
			self.spawn_install(instance.clone())?;
		}
		self.request_route_sync();
		Ok(instance)
	}

	pub async fn get(&self, id: InstanceId) -> Result<Instance> {
		store::fetch(self.db.pool(), id).await
	}

	pub async fn current_script_digest(&self, id: InstanceId) -> Result<Option<String>> {
		let instance = self.get(id).await?;
		Ok(obsidian_loaders::import::directory_digest(&instance.directory)?)
	}

	pub async fn acknowledge_scripts(&self, id: InstanceId, digest: &str, user: UserId) -> Result<()> {
		sqlx::query("UPDATE instances SET script_ack_digest = ?, script_ack_by = ?, script_ack_at = unixepoch() WHERE id = ?")
			.bind(digest)
			.bind(user)
			.bind(id)
			.execute(self.db.pool())
			.await?;
		Ok(())
	}

	pub async fn list_for(&self, user: UserId) -> Result<Vec<Instance>> {
		let is_admin: bool = sqlx::query_scalar("SELECT is_admin FROM users WHERE id = ?")
			.bind(user)
			.fetch_optional(self.db.pool())
			.await?
			.unwrap_or(false);
		let rows = if is_admin {
			sqlx::query_as::<_, store::InstanceRow>(instance_select!("ORDER BY id"))
				.fetch_all(self.db.pool())
				.await?
		} else {
			sqlx::query_as::<_, store::InstanceRow>(instance_select!(
				"WHERE owner_id = ? OR id IN (SELECT instance_id FROM instance_members WHERE user_id = ? AND permissions <> 0) ORDER BY id"
			))
			.bind(user)
			.bind(user)
			.fetch_all(self.db.pool())
			.await?
		};
		rows.into_iter().map(Instance::try_from).collect()
	}

	pub async fn update(&self, id: InstanceId, patch: UpdateInstance) -> Result<Instance> {
		Ok(self.apply_update(id, patch).await?.0)
	}

	pub async fn update_and_wait(&self, id: InstanceId, patch: UpdateInstance) -> Result<Instance> {
		let (instance, install) = self.apply_update(id, patch).await?;
		if let Some(install) = install {
			install
				.await
				.map_err(|_| CommonError::Other("the install task ended without a result".into()))??;
		}
		Ok(instance)
	}

	async fn apply_update(&self, id: InstanceId, patch: UpdateInstance) -> Result<(Instance, Option<InstallOutcome>)> {
		let current = self.get(id).await?;
		let software = software_change(&current, &patch)?;
		self.refuse_upnp(patch.upnp_enabled)?;
		if patch.wake_on_join == Some(true) && current.loader.is_bedrock() {
			return Err(CommonError::Invalid("wake on join answers Java Edition players only, so a Bedrock server cannot sleep".into()));
		}
		if let Some(change) = &software {
			ensure_installable(change.loader, &change.mc_version)?;
			if self.is_installing(id) {
				return Err(CommonError::Conflict("the server is already installing".into()));
			}
			self.ensure_installable(id)?;
		}
		let port = patch.port.unwrap_or(current.port);
		if port != current.port {
			ports::validate(port)?;
			self.check_game_port(current.owner_id, port, current.loader.is_bedrock()).await?;
			self.check_requested_port(port, Some(Owner::instance(id, PortUse::Game))).await?;
			if current.loader.is_bedrock() {
				self.check_requested_port_on(port, Protocol::Udp, Some(Owner::instance(id, PortUse::Game)), true).await?;
			}
		}
		let memory_min = patch.memory_min_mb.unwrap_or(current.memory_min_mb);
		let memory_max = patch.memory_max_mb.unwrap_or(current.memory_max_mb);
		validate_memory(memory_min, memory_max)?;
		let auto_start = patch.auto_start.unwrap_or(current.auto_start);
		if !current.loader.is_bedrock() && (memory_max > current.memory_max_mb || (auto_start && !current.auto_start)) {
			let request = HeapRequest {
				instance: Some(id),
				owner: current.owner_id,
				memory_max_mb: memory_max,
				server_limit_mb: current.memory_limit_mb,
				committed: auto_start || self.is_active_instance(id),
			};
			self.check_heap(request, Counted::Committed).await?;
		}
		crate::args::validate(patch.jvm_args.as_deref().unwrap_or_default(), patch.minecraft_args.as_deref().unwrap_or_default())?;
		let reset_java = software
			.as_ref()
			.is_some_and(|change| change.mc_version != current.mc_version)
			&& patch.java_runtime_id.is_none();
		let java_runtime_id = if reset_java {
			None
		} else {
			patch.java_runtime_id.unwrap_or(current.java_runtime_id)
		};
		if let Some(Some(runtime)) = patch.java_runtime_id {
			self.ensure_java(runtime).await?;
		}
		let name = match patch.name {
			Some(name) => validate_name(&name)?,
			None => current.name.clone(),
		};
		let mut tx = self.db.pool().begin_with(ports::BEGIN_WRITE).await?;
		let slug = match patch.slug.as_deref().map(str::trim) {
			Some(slug) if !slug.is_empty() && !slug.eq_ignore_ascii_case(&current.slug) => Some(slugs::requested(&mut tx, slug, Some(id)).await?),
			_ => None,
		};
		if let Some(slug) = &slug {
			slugs::rename(&mut tx, id, &current.slug, slug).await?;
		}
		if port != current.port {
			ports::claim_game(&mut tx, id, port, current.loader.is_bedrock()).await?;
		}
		sqlx::query(
			"UPDATE instances SET name = ?, jvm_args = ?, minecraft_args = ?, memory_min = ?, memory_max = ?, java_runtime_id = ?, \
			 port = ?, upnp_enabled = ?, rcon_enabled = ?, auto_start = ?, crash_restart = ?, wake_on_join = ?, loader = ?, mc_version = ?, loader_version = ?, \
			 imported = ?, java_component = CASE WHEN ? THEN NULL ELSE java_component END, updated_at = unixepoch() WHERE id = ?",
		)
		.bind(name)
		.bind(patch.jvm_args.unwrap_or_else(|| current.jvm_args.clone()))
		.bind(patch.minecraft_args.unwrap_or_else(|| current.minecraft_args.clone()))
		.bind(i64::from(memory_min))
		.bind(i64::from(memory_max))
		.bind(java_runtime_id)
		.bind(i64::from(port))
		.bind(patch.upnp_enabled.unwrap_or(current.upnp_enabled))
		.bind(patch.rcon_enabled.unwrap_or(current.rcon_enabled))
		.bind(auto_start)
		.bind(patch.crash_restart.unwrap_or(current.crash_restart))
		.bind(patch.wake_on_join.unwrap_or(current.wake_on_join))
		.bind(software.as_ref().map_or(current.loader, |change| change.loader).to_string())
		.bind(software.as_ref().map_or_else(|| current.mc_version.clone(), |change| change.mc_version.clone()))
		.bind(software.as_ref().map_or_else(|| current.loader_version.clone(), |change| change.loader_version.clone()))
		.bind(current.imported && software.is_none())
		.bind(reset_java)
		.bind(id)
		.execute(&mut *tx)
		.await?;
		tx.commit().await?;
		let updated = self.get(id).await?;
		if port != current.port {
			self.sync_port_config(&updated).await?;
		}
		self.refresh_upnp(&current, &updated).await;
		self.rest(id).await;
		if slug.is_some() || port != current.port || software.is_some() {
			self.request_route_sync();
		}
		let install = match software {
			Some(_) => Some(self.spawn_install(updated.clone())?),
			None => None,
		};
		Ok((updated, install))
	}

	pub async fn restore_software(&self, lock: &OperationLock, state: &SoftwareState) -> Result<()> {
		let id = lock.instance_id();
		if self.is_active_instance(id) || self.is_installing(id) {
			return Err(CommonError::Conflict("stop the server before restoring its software".into()));
		}
		sqlx::query(
			"UPDATE instances SET loader = ?, mc_version = ?, loader_version = ?, java_runtime_id = ?, java_component = NULL, updated_at = unixepoch() WHERE id = ?",
		)
		.bind(state.loader.to_string())
		.bind(&state.mc_version)
		.bind(&state.loader_version)
		.bind(state.java_runtime_id)
		.bind(id)
		.execute(self.db.pool())
		.await?;
		Ok(())
	}

	pub async fn delete(&self, id: InstanceId) -> Result<()> {
		let _deleting = self.begin_operation(id, Operation::Deletion)?;
		let instance = self.get(id).await?;
		if let Some(hook) = self.on_delete.get() {
			hook.before_delete(&instance).await;
		}
		if instance.loader.is_proxy() {
			self.release_proxy_links(id).await;
		}
		sqlx::query("DELETE FROM instances WHERE id = ?").bind(id).execute(self.db.pool()).await?;
		self.request_route_sync();
		self.retire_sleeper(id).await;
		self.live().remove(&id);
		if let Err(error) = self.metrics.forget(id).await {
			tracing::warn!(%error, instance = id, "could not delete the performance history");
		}
		let _ = tokio::fs::remove_file(obsidian_runner::RunnerConfig::path(&self.paths, id)).await;
		self.remove_server_tmp_dir(id).await;
		self.remove_banner(id).await;
		match tokio::fs::remove_dir_all(&instance.directory).await {
			Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
			_ => Ok(()),
		}
	}

	/// Removes a server whose creation was cancelled, after stopping the install that may still be running for it.
	pub async fn discard(&self, id: InstanceId) -> Result<()> {
		if let Some(Some(install)) = self.installing().get(&id) {
			install.cancel();
		}
		let deadline = tokio::time::Instant::now() + DISCARD_WAIT;
		while self.is_installing(id) && tokio::time::Instant::now() < deadline {
			tokio::time::sleep(DISCARD_POLL).await;
		}
		self.delete(id).await
	}

	pub fn instance_dir(&self, id: InstanceId) -> PathBuf {
		self.paths.instance_dir(id)
	}

	pub(crate) fn live(&self) -> MutexGuard<'_, HashMap<InstanceId, Live>> {
		self.live.lock().unwrap_or_else(PoisonError::into_inner)
	}

	pub(crate) fn installing(&self) -> MutexGuard<'_, HashMap<InstanceId, Option<TaskHandle>>> {
		self.installing.lock().unwrap_or_else(PoisonError::into_inner)
	}

	pub(crate) fn is_installing(&self, id: InstanceId) -> bool {
		self.installing().contains_key(&id)
	}

	pub async fn upnp_default(&self) -> Result<bool> {
		let value: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = ?")
			.bind(UPNP_DEFAULT_KEY)
			.fetch_optional(self.db.pool())
			.await?;
		Ok(value.as_deref() == Some("true"))
	}

	pub async fn ensure_quota(&self, owner: UserId) -> Result<()> {
		let pool = self.db.pool();
		let (is_admin, limit, suspended): (bool, i64, bool) =
			sqlx::query_as("SELECT is_admin, instance_limit, suspended_at IS NOT NULL FROM users WHERE id = ?")
				.bind(owner)
				.fetch_optional(pool)
				.await?
				.ok_or_else(|| CommonError::NotFound(format!("user {owner}")))?;
		if suspended {
			return Err(CommonError::Forbidden("your account is suspended, so it can't create servers".into()));
		}
		if is_admin {
			return Ok(());
		}
		let owned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instances WHERE owner_id = ?")
			.bind(owner)
			.fetch_one(pool)
			.await?;
		if owned >= limit {
			return Err(CommonError::Forbidden("your instance limit has been reached".into()));
		}
		Ok(())
	}

	pub(crate) async fn ensure_java(&self, runtime: i64) -> Result<()> {
		if self.java.list().await?.iter().any(|candidate| candidate.id == runtime) {
			Ok(())
		} else {
			Err(CommonError::NotFound(format!("java runtime {runtime}")))
		}
	}
}

fn validate_name(name: &str) -> Result<String> {
	let name = name.trim();
	if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
		return Err(CommonError::Invalid(format!("instance name must be 1 to {MAX_NAME_CHARS} characters")));
	}
	Ok(name.to_owned())
}

fn validate_memory(min: u32, max: u32) -> Result<()> {
	if min == 0 || min > max {
		return Err(CommonError::Invalid("memory minimum must be at least 1 MB and not exceed the maximum".into()));
	}
	Ok(())
}
