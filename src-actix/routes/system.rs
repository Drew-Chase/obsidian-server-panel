use actix_web::{HttpResponse, get, web};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_java::{MemoryAdvice, MemoryPlan, assess_memory};
use serde::{Deserialize, Serialize};
use sysinfo::{MemoryRefreshKind, RefreshKind, System};
use utoipa::{IntoParams, ToSchema};

use obsidian_common::CommonError;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

const MB: u64 = 1024 * 1024;
const OS_RESERVE_MB: u64 = 1024;
const RECOMMENDED_SHARE_PERCENT: u64 = 75;
const RECOMMENDED_CAP_MB: u64 = 8192;

#[derive(Debug, Serialize, ToSchema)]
pub struct MemoryLimits {
	pub total_mb: u64,
	pub usable_mb: u64,
	pub recommended_mb: u64,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct AdviceQuery {
	pub memory_max_mb: u32,
	pub instance_id: Option<InstanceId>,
}

fn limits(total_bytes: u64) -> MemoryLimits {
	let total_mb = total_bytes / MB;
	let usable_mb = total_mb.saturating_sub(OS_RESERVE_MB);
	let recommended_mb = (usable_mb * RECOMMENDED_SHARE_PERCENT / 100).min(RECOMMENDED_CAP_MB);
	MemoryLimits { total_mb, usable_mb, recommended_mb }
}

fn host_limits() -> ApiResult<MemoryLimits> {
	let system = System::new_with_specifics(RefreshKind::nothing().with_memory(MemoryRefreshKind::everything()))
		.map_err(|error| CommonError::Other(error.to_string()))?;
	Ok(limits(system.total_memory()))
}

#[utoipa::path(
	get,
	path = "/api/v1/system/memory",
	tag = "system",
	responses((status = 200, description = "Memory the host has and the limits a server should respect", body = MemoryLimits))
)]
#[get("/system/memory")]
pub async fn memory_limits(_user: AuthUser, _state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host_limits()?))
}

#[utoipa::path(
	get,
	path = "/api/v1/system/memory-advice",
	tag = "system",
	params(AdviceQuery),
	responses(
		(status = 200, description = "Warnings about a maximum heap on this host", body = Vec<MemoryAdvice>),
		(status = 403, description = "The caller cannot edit the settings of `instance_id`")
	)
)]
#[get("/system/memory-advice")]
pub async fn memory_advice(
	user: AuthUser,
	state: web::Data<AppState>,
	query: web::Query<AdviceQuery>,
) -> ApiResult<HttpResponse> {
	if let Some(id) = query.instance_id {
		require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	}
	let host = host_limits()?;
	let others = state.instances.memory_commitment(query.instance_id).await?;
	Ok(HttpResponse::Ok().json(assess_memory(MemoryPlan {
		max_mb: query.memory_max_mb,
		host_total_mb: host.total_mb,
		host_usable_mb: host.usable_mb,
		others_mb: others.total_mb,
		others_count: others.count,
	})))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(memory_limits).service(memory_advice);
}
