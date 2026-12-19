use actix_web::{HttpResponse, delete, get, post, web};
use obsidian_auth::AuthUser as User;
use obsidian_backups::ArchivedServer;
use obsidian_common::CommonError;

use super::backups::BackupStarted;
use super::streaming;
use crate::auth::AuthUser;
use crate::deleted_recovery::{self, RecoverRequest};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_deleted).service(remove_deleted).service(download_deleted).service(recover_deleted);
}

fn may_manage(user: &User, archived: &ArchivedServer) -> bool {
	user.is_admin || archived.server.as_ref().and_then(|server| server.owner_id) == Some(user.id)
}

async fn managed(state: &AppState, user: &User, key: &str) -> ApiResult<ArchivedServer> {
	let archived = state.backups.deleted_server(key).await?;
	if !may_manage(user, &archived) {
		let reason = "only the owner of the deleted server or an administrator may use these backups";
		return Err(CommonError::Forbidden(reason.into()).into());
	}
	Ok(archived)
}

#[utoipa::path(
	get,
	path = "/api/v1/backups/deleted",
	tag = "backups",
	responses((
		status = 200,
		description = "Backups kept from deleted servers that the caller owned, or all of them for an administrator",
		body = Vec<ArchivedServer>,
	))
)]
#[get("/backups/deleted")]
pub async fn list_deleted(state: web::Data<AppState>, user: AuthUser) -> ApiResult<web::Json<Vec<ArchivedServer>>> {
	let mut archived = state.backups.deleted_servers().await?;
	archived.retain(|entry| may_manage(&user, entry));
	Ok(web::Json(archived))
}

#[utoipa::path(
	delete,
	path = "/api/v1/backups/deleted/{key}",
	tag = "backups",
	params(("key" = String, Path, description = "Kept backup set")),
	responses(
		(status = 204, description = "The kept backups were deleted"),
		(status = 403, description = "Only the deleted server's owner or an administrator may delete them"),
		(status = 404, description = "No such backup set"),
	)
)]
#[delete("/backups/deleted/{key}")]
pub async fn remove_deleted(state: web::Data<AppState>, user: AuthUser, path: web::Path<String>) -> ApiResult<HttpResponse> {
	let key = path.into_inner();
	managed(&state, &user, &key).await?;
	state.backups.remove_deleted(&key).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	get,
	path = "/api/v1/backups/deleted/{key}/{snap}/download",
	tag = "backups",
	params(
		("key" = String, Path, description = "Kept backup set"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	responses(
		(status = 200, description = "Snapshot as a streamed zip archive", content_type = "application/zip"),
		(status = 403, description = "Only the deleted server's owner or an administrator may download it"),
		(status = 404, description = "Snapshot not found"),
	)
)]
#[get("/backups/deleted/{key}/{snap}/download")]
pub async fn download_deleted(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
) -> ApiResult<HttpResponse> {
	let (key, snap) = path.into_inner();
	let archived = managed(&state, &user, &key).await?;
	if !archived.snapshots.iter().any(|info| info.id == snap && !info.damaged) {
		return Err(CommonError::NotFound(format!("snapshot {snap}")).into());
	}
	let (writer, body) = streaming::channel();
	let backups = state.backups.clone();
	let export = snap.clone();
	tokio::spawn(async move {
		if let Err(error) = backups.export_deleted_zip(&key, &export, writer).await {
			tracing::error!(%error, key, "download of a deleted server's backup aborted");
		}
	});
	Ok(streaming::zip_response(&format!("{snap}.zip"), body))
}

#[utoipa::path(
	post,
	path = "/api/v1/backups/deleted/{key}/{snap}/restore",
	tag = "backups",
	params(
		("key" = String, Path, description = "Kept backup set"),
		("snap" = String, Path, description = "Snapshot id"),
	),
	request_body = RecoverRequest,
	responses(
		(status = 202, description = "A new server is being created from the snapshot as a background task", body = BackupStarted),
		(status = 400, description = "The EULA was not accepted, or a version is invalid"),
		(status = 403, description = "Only the deleted server's owner or an administrator may restore it"),
		(status = 404, description = "Snapshot not found"),
		(status = 409, description = "The server type or Minecraft version is unknown and must be chosen"),
	)
)]
#[post("/backups/deleted/{key}/{snap}/restore")]
pub async fn recover_deleted(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
	body: web::Json<RecoverRequest>,
) -> ApiResult<HttpResponse> {
	let (key, snap) = path.into_inner();
	let archived = managed(&state, &user, &key).await?;
	let recovery = deleted_recovery::plan(&archived, &snap, body.into_inner())?;
	let task = state.tasks.create("backup_recover", format!("Restore {} from a backup", recovery.name()), Some(user.id));
	let task_id = task.id();
	let (instances, backups, owner) = (state.instances.clone(), state.backups.clone(), user.id);
	tokio::spawn(async move {
		deleted_recovery::run(&instances, &backups, &task, owner, recovery).await;
	});
	Ok(HttpResponse::Accepted().json(BackupStarted { task_id }))
}
