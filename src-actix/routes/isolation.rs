//! Whether servers start confined to their own folder, and what the kernel lets the sandbox enforce.

use actix_web::{HttpResponse, get, web};
use obsidian_instances::InstanceManager;
use obsidian_sandbox::Support;
use serde::Serialize;
use utoipa::{OpenApi, ToSchema};

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct IsolationView {
	/// Servers can only be confined on Linux.
	pub platform_supported: bool,
	/// False when `OBSIDIAN_SANDBOX=off`.
	pub enabled: bool,
	/// The kernel's Landlock ABI version, 0 when it has none or it is turned off.
	pub landlock_abi: u32,
	/// Servers write only to their own folder (Linux 5.19).
	pub filesystem: bool,
	/// Servers can name only their own TCP ports to listen on (Linux 6.7). They may still ask for any free port.
	pub tcp_bind: bool,
	/// Servers cannot signal processes outside their sandbox, such as the panel (Linux 6.12).
	pub signals: bool,
	/// Servers cannot reach other servers' supervisors through their sockets (Linux 7.1).
	pub unix_sockets: bool,
}

pub fn view(instances: &InstanceManager) -> IsolationView {
	let support = Support::current();
	let applies = instances.sandbox_applies();
	IsolationView {
		platform_supported: cfg!(target_os = "linux"),
		enabled: instances.sandbox_enabled(),
		landlock_abi: support.abi(),
		filesystem: applies,
		tcp_bind: applies && support.tcp_bind(),
		signals: applies && support.signals(),
		unix_sockets: applies && support.unix_sockets(),
	}
}

pub fn announce(instances: &InstanceManager) {
	let isolation = view(instances);
	if !isolation.platform_supported {
		return;
	}
	if !isolation.enabled {
		tracing::warn!("OBSIDIAN_SANDBOX is off, so servers start without isolation and can write anywhere this account can");
	} else if !isolation.filesystem {
		tracing::warn!(abi = isolation.landlock_abi, "this kernel has no usable Landlock (Linux 5.19 or later), so servers start without isolation");
	} else if !(isolation.tcp_bind && isolation.signals && isolation.unix_sockets) {
		tracing::info!(
			abi = isolation.landlock_abi,
			tcp_bind = isolation.tcp_bind,
			signals = isolation.signals,
			unix_sockets = isolation.unix_sockets,
			"servers are confined to their folders; this kernel cannot enforce every other restriction"
		);
	} else {
		tracing::info!(abi = isolation.landlock_abi, "servers are confined to their folders and ports");
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/system/isolation",
	tag = "system",
	responses((status = 200, description = "How servers started from now on are isolated on this host", body = IsolationView))
)]
#[get("/system/isolation")]
pub async fn isolation_status(_user: AuthUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(view(&state.instances)))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(isolation_status);
}

#[derive(OpenApi)]
#[openapi(paths(isolation_status), components(schemas(IsolationView)))]
pub struct IsolationApi;
