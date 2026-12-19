use actix_web::{HttpResponse, get, web};
use futures_util::future::try_join_all;
use obsidian_auth::Permission;
use std::path::PathBuf;

use obsidian_common::quota;
use obsidian_common::{DiskLevel, InstanceId, Volume};
use obsidian_java::{MemoryAdvice, MemoryPlan, assess_memory};
use serde::{Deserialize, Serialize};
use sysinfo::{MemoryRefreshKind, RefreshKind, System};
use utoipa::{IntoParams, ToSchema};

use obsidian_common::CommonError;

use crate::auth::{AuthUser, require_instance_perm};
use crate::disk_monitor;
use crate::error::ApiResult;
use crate::routes::settings::disk_warn_gb;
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
	/// The most heap a server of the caller may get under the panel's and their own memory limits. `null` for no limit.
	pub heap_limit_mb: Option<u32>,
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
	MemoryLimits { total_mb, usable_mb, recommended_mb, heap_limit_mb: None }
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
pub async fn memory_limits(user: AuthUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	let mut limits = host_limits()?;
	limits.heap_limit_mb = state.instances.heap_ceiling(user.id).await?;
	if let Some(ceiling) = limits.heap_limit_mb {
		limits.recommended_mb = limits.recommended_mb.min(u64::from(ceiling));
	}
	Ok(HttpResponse::Ok().json(limits))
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

#[derive(Debug, Serialize, ToSchema)]
pub struct VolumeView {
	pub id: String,
	pub total_bytes: u64,
	pub available_bytes: u64,
	/// Free space kept back for running servers. New backups, uploads and installs are refused below it.
	pub reserve_bytes: u64,
	/// `ok`, `low` (under the administrator's threshold) or `critical` (under the reserve).
	pub level: String,
	/// What the panel keeps on the volume: `data`, `instances` and `backups`.
	pub holds: Vec<String>,
	/// Folder on the volume. Only administrators see it.
	pub path: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InstanceDisk {
	pub id: InstanceId,
	/// Size of the server's folder.
	pub bytes: u64,
	/// Size of the server's backups. Omitted without the permission to see backups.
	pub backup_bytes: Option<u64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DiskView {
	/// Gigabytes of free space below which administrators are warned. `0` means never.
	pub warn_gb: u64,
	pub volumes: Vec<VolumeView>,
	pub instances: Vec<InstanceDisk>,
	/// Disk quotas that cover the caller's servers, or every quota for administrators. Usage is measured every few minutes.
	pub quotas: Vec<QuotaView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QuotaView {
	pub label: String,
	pub limit_bytes: u64,
	pub used_bytes: u64,
}

fn quota_views(user: &AuthUser, dirs: &[PathBuf]) -> Vec<QuotaView> {
	let dirs: Vec<PathBuf> = dirs.iter().map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.clone())).collect();
	quota::current()
		.into_iter()
		.filter(|scope| user.is_admin || scope.roots.iter().any(|root| dirs.iter().any(|dir| dir.starts_with(root))))
		.map(|scope| QuotaView { label: scope.label, limit_bytes: scope.limit, used_bytes: scope.used })
		.collect()
}

fn volume_view(volume: Volume, admin: bool) -> VolumeView {
	let level = match volume.level {
		DiskLevel::Ok => "ok",
		DiskLevel::Low => "low",
		DiskLevel::Critical => "critical",
	};
	VolumeView {
		id: volume.id,
		total_bytes: volume.space.total,
		available_bytes: volume.space.available,
		reserve_bytes: volume.reserve,
		level: level.to_owned(),
		holds: volume.holds.into_iter().map(str::to_owned).collect(),
		path: admin.then(|| volume.path.display().to_string()),
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/system/disk",
	tag = "system",
	responses((status = 200, description = "Free space on the disks the panel uses, and what each server and its backups take", body = DiskView))
)]
#[get("/system/disk")]
pub async fn disk_usage(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	let volumes = disk_monitor::measure(&state).await?;
	let instances = state.instances.list_for(user.id).await?;
	let usage = try_join_all(instances.iter().map(|instance| async {
		let permission = state.auth.instance_permission(&user, instance.id).await?;
		let bytes = state.dir_sizes.size(&instance.directory).await;
		let backup_bytes = if permission.contains(Permission::BACKUPS_DOWNLOAD) {
			Some(state.dir_sizes.size(&state.backups.instance_dir(instance.id)).await)
		} else {
			None
		};
		ApiResult::Ok(InstanceDisk { id: instance.id, bytes, backup_bytes })
	}))
	.await?;
	Ok(HttpResponse::Ok().json(DiskView {
		warn_gb: disk_warn_gb(&state).await?,
		volumes: volumes.into_iter().map(|volume| volume_view(volume, user.is_admin)).collect(),
		quotas: quota_views(&user, &instances.iter().map(|instance| instance.directory.clone()).collect::<Vec<_>>()),
		instances: usage,
	}))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(memory_limits).service(memory_advice).service(disk_usage);
}
