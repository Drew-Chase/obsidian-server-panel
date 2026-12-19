use actix_web::{get, put, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_backups::{BackupLimits, BackupQuota, UserBackupQuota};
use obsidian_common::{CommonError, InstanceId, UserId};

use crate::auth::{AuthUser, Provisioner, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(instance_limits).service(set_instance_limits).service(user_limits).service(set_user_limits);
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/backup-limits",
	tag = "backups",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The limits of the server and its owner, and how much of them is used", body = BackupQuota),
		(status = 403, description = "Missing backups.download"),
		(status = 404, description = "Instance not found"),
	)
)]
#[get("/instances/{id}/backup-limits")]
pub async fn instance_limits(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<web::Json<BackupQuota>> {
	let instance = path.into_inner();
	require_instance_perm(&state, &user, instance, Permission::BACKUPS_DOWNLOAD).await?;
	Ok(web::Json(state.backups.quota(instance).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/backup-limits",
	tag = "backups",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = BackupLimits,
	responses(
		(status = 200, description = "Limits saved. Omitted or null fields are unlimited", body = BackupQuota),
		(status = 403, description = "Administrator only"),
		(status = 404, description = "Instance not found"),
	)
)]
#[put("/instances/{id}/backup-limits")]
pub async fn set_instance_limits(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<BackupLimits>,
) -> ApiResult<web::Json<BackupQuota>> {
	if !user.is_admin {
		return Err(CommonError::Forbidden("only administrators can set backup limits".into()).into());
	}
	let instance = path.into_inner();
	let quota = state.backups.set_server_limits(instance, &body).await?;
	state.activity.record(NewActivity::new(instance, user.actor(), Action::BackupsLimits));
	Ok(web::Json(quota))
}

#[utoipa::path(
	get,
	path = "/api/v1/users/{id}/backup-limits",
	tag = "users",
	params(("id" = i64, Path, description = "User id")),
	responses(
		(status = 200, description = "The limits shared by every server the user owns, and how much of them is used", body = UserBackupQuota),
		(status = 403, description = "Administrator or service token only"),
		(status = 404, description = "Unknown user"),
	)
)]
#[get("/users/{id}/backup-limits")]
pub async fn user_limits(
	state: web::Data<AppState>,
	_by: Provisioner,
	path: web::Path<UserId>,
) -> ApiResult<web::Json<UserBackupQuota>> {
	Ok(web::Json(state.backups.user_quota(path.into_inner()).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/users/{id}/backup-limits",
	tag = "users",
	params(("id" = i64, Path, description = "User id")),
	request_body = BackupLimits,
	responses(
		(status = 200, description = "Limits saved. Omitted or null fields are unlimited", body = UserBackupQuota),
		(status = 403, description = "Administrator or service token only"),
		(status = 404, description = "Unknown user"),
	)
)]
#[put("/users/{id}/backup-limits")]
pub async fn set_user_limits(
	state: web::Data<AppState>,
	_by: Provisioner,
	path: web::Path<UserId>,
	body: web::Json<BackupLimits>,
) -> ApiResult<web::Json<UserBackupQuota>> {
	Ok(web::Json(state.backups.set_user_limits(path.into_inner(), &body).await?))
}
