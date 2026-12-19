use actix_web::{HttpResponse, delete, get, post, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_backups::OffsiteListing;
use obsidian_common::{CommonError, InstanceId};
use serde::Deserialize;

use super::backups::{BackupStarted, RestoreRequest};
use super::files::util::display_path;
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::offsite_jobs::restore_offsite_now;
use crate::schedule_executor::is_live;
use crate::state::AppState;

const FROM_OFFSITE: &str = "From off-site storage";

#[derive(Debug, Deserialize)]
pub struct ListQuery {
	#[serde(default)]
	pub refresh: bool,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_offsite)
		.service(upload_backup)
		.service(restore_offsite)
		.service(pull_offsite)
		.service(delete_offsite);
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/backups/offsite",
	tag = "backups",
	params(
		("id" = i64, Path, description = "Instance id"),
		("refresh" = Option<bool>, Query, description = "Check the bucket again instead of answering from the panel's index"),
	),
	responses(
		(status = 200, description = "Off-site copies, newest first", body = OffsiteListing),
		(status = 403, description = "Missing backups.download"),
	)
)]
#[get("/instances/{id}/backups/offsite")]
pub async fn list_offsite(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	query: web::Query<ListQuery>,
) -> ApiResult<web::Json<OffsiteListing>> {
	let instance = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_DOWNLOAD).await?;
	Ok(web::Json(state.backups.offsite_list(instance, query.refresh).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/backups/{snap}/upload",
	tag = "backups",
	params(
		("id" = i64, Path, description = "Instance id"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	responses(
		(status = 202, description = "Copying to off-site storage as a background task", body = BackupStarted),
		(status = 403, description = "Missing backups.create"),
		(status = 404, description = "Snapshot not found"),
		(status = 409, description = "Off-site storage is not set up"),
	)
)]
#[post("/instances/{id}/backups/{snap}/upload")]
pub async fn upload_backup(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<HttpResponse> {
	let (instance, snap) = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_CREATE).await?;
	if !state.backups.offsite_state().configured {
		return Err(CommonError::Conflict("off-site storage is not set up. An administrator can add it in Settings".into()).into());
	}
	state.backups.get(instance, &snap).await?;
	let task_id = state.offsite.upload(instance, &snap, Some(user.id), false);
	state.activity.record(NewActivity::new(instance, user.actor(), Action::BackupsUpload).target(snap));
	Ok(HttpResponse::Accepted().json(BackupStarted { task_id }))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/backups/offsite/{snap}/restore",
	tag = "backups",
	params(
		("id" = i64, Path, description = "Instance id"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	request_body = Option<RestoreRequest>,
	responses(
		(status = 202, description = "Copying the backup back if needed, then restoring it, as a background task", body = BackupStarted),
		(status = 403, description = "Missing backups.restore"),
		(status = 409, description = "The server is running, or off-site storage is not set up"),
	)
)]
#[post("/instances/{id}/backups/offsite/{snap}/restore")]
pub async fn restore_offsite(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	body: Option<web::Json<RestoreRequest>>,
) -> ApiResult<HttpResponse> {
	let (instance, snap) = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_RESTORE).await?;
	if is_live(&state.instances, instance).await? {
		return Err(CommonError::Conflict("stop the server before restoring a backup".into()).into());
	}
	let name = state.instances.get(instance).await?.name;
	let task = state.tasks.create("backup_restore", format!("Restore off-site backup of {name}"), Some(user.id));
	let task_id = task.id();
	let subpath = body.and_then(|body| body.into_inner().path);
	let details = match subpath.as_deref() {
		Some(path) => format!("{FROM_OFFSITE}. Only {}", display_path(path)),
		None => FROM_OFFSITE.to_owned(),
	};
	state.activity.record(NewActivity::new(instance, user.actor(), Action::BackupsRestore).target(snap.clone()).details(details));
	let (instances, backups, bus) = (state.instances.clone(), state.backups.clone(), state.bus.clone());
	tokio::spawn(async move {
		let _ = restore_offsite_now(&instances, &backups, &bus, &task, instance, &snap, subpath).await;
	});
	Ok(HttpResponse::Accepted().json(BackupStarted { task_id }))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/backups/offsite/{snap}/pull",
	tag = "backups",
	params(
		("id" = i64, Path, description = "Instance id"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	responses(
		(status = 202, description = "Copying the backup back into the panel as a background task", body = BackupStarted),
		(status = 403, description = "Missing backups.create"),
		(status = 409, description = "Off-site storage is not set up"),
	)
)]
#[post("/instances/{id}/backups/offsite/{snap}/pull")]
pub async fn pull_offsite(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<HttpResponse> {
	let (instance, snap) = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_CREATE).await?;
	if !state.backups.offsite_state().configured {
		return Err(CommonError::Conflict("off-site storage is not set up".into()).into());
	}
	let task_id = state.offsite.pull(instance, &snap, Some(user.id));
	Ok(HttpResponse::Accepted().json(BackupStarted { task_id }))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/backups/offsite/{snap}",
	tag = "backups",
	params(
		("id" = i64, Path, description = "Instance id"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	responses(
		(status = 204, description = "The off-site copy was removed; a copy in the panel stays"),
		(status = 403, description = "Missing backups.delete"),
		(status = 409, description = "The backup is locked, or off-site storage is not set up"),
	)
)]
#[delete("/instances/{id}/backups/offsite/{snap}")]
pub async fn delete_offsite(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<HttpResponse> {
	let (instance, snap) = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_DELETE).await?;
	state.backups.delete_offsite(instance, &snap).await?;
	state.activity.record(NewActivity::new(instance, user.actor(), Action::BackupsOffsiteDelete).target(snap));
	Ok(HttpResponse::NoContent().finish())
}
