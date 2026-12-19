pub mod uploads;

use actix_web::{HttpResponse, delete, get, post, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_worlds::{
	CreateWorldRequest, ImportWorldRequest, PendingChange, ResetWorldRequest, WorldBackupOption, WorldChange, WorldList,
	WorldTaskStarted,
};

use super::files::archive::stream_zip;
use super::files::uploads::{discard_upload, part_path, read_upload_meta};
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_worlds)
		.service(create_world)
		.service(reset_world)
		.service(import_world)
		.service(download_world)
		.service(activate_world)
		.service(delete_world)
		.configure(uploads::configure);
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/worlds",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The worlds in the server folder, the active one first", body = WorldList),
		(status = 403, description = "Missing files.read"),
		(status = 404, description = "Instance not found"),
	)
)]
#[get("/instances/{id}/worlds")]
pub async fn list_worlds(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<WorldList>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	Ok(web::Json(state.worlds.list(id).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/worlds/{name}/download",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id"), ("name" = String, Path, description = "World folder")),
	responses(
		(status = 200, description = "The world and its dimension folders as a streamed zip", content_type = "application/zip"),
		(status = 403, description = "Missing files.read"),
		(status = 404, description = "No such world"),
	)
)]
#[get("/instances/{id}/worlds/{name}/download")]
pub async fn download_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<HttpResponse> {
	let (id, name) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	let folders = state.worlds.folders(id, &name).await?;
	stream_zip(&format!("{name}.zip"), folders, state.instances.instance_dir(id)).await
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = CreateWorldRequest,
	responses(
		(status = 202, description = "The server loads the new world, generated from the seed on its next start", body = WorldTaskStarted),
		(status = 400, description = "Invalid name or seed"),
		(status = 403, description = "Missing settings.edit, or backups.create for the backup"),
		(status = 409, description = "The server is running, busy, or the name is taken"),
	)
)]
#[post("/instances/{id}/worlds")]
pub async fn create_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(request): web::Json<CreateWorldRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	authorize(&state, &user, id, Permission::SETTINGS_EDIT, request.backup).await?;
	let change = WorldChange::Create { name: request.name, seed: request.seed };
	let pending = state.worlds.begin(id, change, Some(user.id)).await?;
	Ok(spawn_change(&state, id, pending, request.backup, None))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/reset",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ResetWorldRequest,
	responses(
		(status = 202, description = "The active world is deleted and generated again on the next start", body = WorldTaskStarted),
		(status = 403, description = "Missing files.delete and settings.edit, or backups.create for the backup"),
		(status = 409, description = "The server is running or busy"),
	)
)]
#[post("/instances/{id}/worlds/reset")]
pub async fn reset_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(request): web::Json<ResetWorldRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	authorize(&state, &user, id, Permission::FILES_DELETE | Permission::SETTINGS_EDIT, request.backup).await?;
	let pending = state.worlds.begin(id, WorldChange::Reset { seed: request.seed }, Some(user.id)).await?;
	Ok(spawn_change(&state, id, pending, request.backup, None))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/import",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ImportWorldRequest,
	responses(
		(status = 202, description = "The uploaded zip is unpacked as a world", body = WorldTaskStarted),
		(status = 400, description = "Invalid name"),
		(status = 403, description = "Missing files.write, files.delete to replace, settings.edit to activate, or backups.create"),
		(status = 404, description = "Unknown upload"),
		(status = 409, description = "The server is running or busy, the upload is incomplete, or the name is taken"),
	)
)]
#[post("/instances/{id}/worlds/import")]
pub async fn import_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(request): web::Json<ImportWorldRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	let mut needed = Permission::FILES_WRITE;
	if request.replace {
		needed |= Permission::FILES_DELETE;
	}
	if request.activate {
		needed |= Permission::SETTINGS_EDIT;
	}
	authorize(&state, &user, id, needed, request.backup).await?;
	let meta = read_upload_meta(&state, &request.upload_id).await?;
	if meta.world != Some(id) {
		return Err(CommonError::NotFound("upload does not exist".into()).into());
	}
	let archive = part_path(&state, &request.upload_id);
	let received = tokio::fs::metadata(&archive).await.map_or(0, |metadata| metadata.len());
	if received != meta.size {
		return Err(CommonError::Conflict(format!("upload incomplete: {received} of {} bytes", meta.size)).into());
	}
	let change = WorldChange::Import {
		archive,
		name: request.name,
		replace: request.replace,
		activate: request.activate,
	};
	let pending = state.worlds.begin(id, change, Some(user.id)).await?;
	Ok(spawn_change(&state, id, pending, request.backup, Some(request.upload_id)))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/{name}/activate",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id"), ("name" = String, Path, description = "World folder")),
	request_body = Option<WorldBackupOption>,
	responses(
		(status = 202, description = "The server loads this world from its next start", body = WorldTaskStarted),
		(status = 403, description = "Missing settings.edit, or backups.create for the backup"),
		(status = 404, description = "No such world"),
		(status = 409, description = "The server is running or busy, or already loads this world"),
	)
)]
#[post("/instances/{id}/worlds/{name}/activate")]
pub async fn activate_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	body: Option<web::Json<WorldBackupOption>>,
) -> ApiResult<HttpResponse> {
	let (id, name) = path.into_inner();
	let backup = body.is_none_or(|body| body.backup);
	authorize(&state, &user, id, Permission::SETTINGS_EDIT, backup).await?;
	let pending = state.worlds.begin(id, WorldChange::Activate { name }, Some(user.id)).await?;
	Ok(spawn_change(&state, id, pending, backup, None))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/worlds/{name}",
	tag = "worlds",
	params(
		("id" = i64, Path, description = "Instance id"),
		("name" = String, Path, description = "World folder"),
		("backup" = Option<bool>, Query, description = "Back up the server first; defaults to true"),
	),
	responses(
		(status = 202, description = "The world and its dimension folders are deleted", body = WorldTaskStarted),
		(status = 403, description = "Missing files.delete, or backups.create for the backup"),
		(status = 404, description = "No such world"),
		(status = 409, description = "The server is running or busy, or the world is the active one"),
	)
)]
#[delete("/instances/{id}/worlds/{name}")]
pub async fn delete_world(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	query: web::Query<WorldBackupOption>,
) -> ApiResult<HttpResponse> {
	let (id, name) = path.into_inner();
	authorize(&state, &user, id, Permission::FILES_DELETE, query.backup).await?;
	let pending = state.worlds.begin(id, WorldChange::Delete { name }, Some(user.id)).await?;
	Ok(spawn_change(&state, id, pending, query.backup, None))
}

async fn authorize(state: &AppState, user: &AuthUser, id: InstanceId, mut needed: Permission, backup: bool) -> ApiResult<()> {
	if backup {
		needed |= Permission::BACKUPS_CREATE;
	}
	require_instance_perm(state, user, id, needed).await
}

/// Runs the change in the background, then refreshes what depends on the world: the world map render and the record of
/// where a replaced world was downloaded from.
fn spawn_change(state: &AppState, id: InstanceId, pending: PendingChange, backup: bool, upload: Option<String>) -> HttpResponse {
	let task_id = pending.task_id();
	let state = state.clone();
	tokio::spawn(async move {
		let outcome = state.worlds.run(pending, backup).await;
		if let Some(upload_id) = upload {
			let _ = discard_upload(&state, &upload_id).await;
		}
		let Ok(outcome) = outcome else { return };
		if outcome.active_changed {
			state.worldmap.forget_world(id);
		}
		if let Some(level) = &outcome.replaced
			&& let Err(error) = state.content.forget_world_source(id, level).await
		{
			tracing::warn!(%error, instance = id, "could not forget where the replaced world came from");
		}
	});
	HttpResponse::Accepted().json(WorldTaskStarted { task_id })
}
