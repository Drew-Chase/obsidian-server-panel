//! Chunked uploads of world archives. The archive stays in the upload folder until `worlds/import` unpacks it.

use actix_web::{HttpResponse, delete, get, post, put, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::routes::files::uploads::{
	CreateUploadRequest, OffsetQuery, UploadMeta, UploadStatus, append_chunk, begin_upload, discard_upload, read_upload_meta,
	upload_progress,
};
use crate::state::AppState;

const ARCHIVE_NAME: &str = "world.zip";

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(create_world_upload)
		.service(world_upload_status)
		.service(world_upload_chunk)
		.service(finalize_world_upload)
		.service(cancel_world_upload);
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/world-uploads",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = CreateUploadRequest,
	responses((status = 201, description = "Upload session created; `path` is ignored", body = UploadStatus))
)]
#[post("/instances/{id}/world-uploads")]
pub async fn create_world_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<CreateUploadRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_WRITE).await?;
	state.instances.get(id).await?;
	let meta = UploadMeta {
		instance: None,
		draft: None,
		world: Some(id),
		path: ARCHIVE_NAME.to_owned(),
		size: body.size,
	};
	Ok(HttpResponse::Created().json(begin_upload(&state, meta).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/world-uploads/{upload_id}",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses((status = 200, description = "Upload progress", body = UploadStatus), (status = 404, description = "Unknown upload"))
)]
#[get("/instances/{id}/world-uploads/{upload_id}")]
pub async fn world_upload_status(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<web::Json<UploadStatus>> {
	let (id, upload_id) = path.into_inner();
	let meta = world_upload(&state, &user, id, &upload_id).await?;
	Ok(web::Json(upload_progress(&state, upload_id, meta).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/world-uploads/{upload_id}",
	tag = "worlds",
	params(
		("id" = i64, Path, description = "Instance id"),
		("upload_id" = String, Path, description = "Upload session id"),
		("offset" = u64, Query, description = "Byte offset this chunk starts at; must equal the current offset"),
	),
	request_body(content = Vec<u8>, content_type = "application/octet-stream"),
	responses((status = 200, description = "Chunk stored", body = UploadStatus), (status = 409, description = "Offset mismatch or concurrent write"))
)]
#[put("/instances/{id}/world-uploads/{upload_id}")]
pub async fn world_upload_chunk(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	query: web::Query<OffsetQuery>,
	payload: web::Payload,
) -> ApiResult<web::Json<UploadStatus>> {
	let (id, upload_id) = path.into_inner();
	let meta = world_upload(&state, &user, id, &upload_id).await?;
	Ok(web::Json(append_chunk(&state, &upload_id, &meta, query.offset, payload).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/world-uploads/{upload_id}/finalize",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses(
		(status = 200, description = "Every byte arrived; import it with worlds/import", body = UploadStatus),
		(status = 409, description = "Upload incomplete"),
	)
)]
#[post("/instances/{id}/world-uploads/{upload_id}/finalize")]
pub async fn finalize_world_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<web::Json<UploadStatus>> {
	let (id, upload_id) = path.into_inner();
	let meta = world_upload(&state, &user, id, &upload_id).await?;
	let status = upload_progress(&state, upload_id, meta).await?;
	if status.offset != status.size {
		return Err(CommonError::Conflict(format!("upload incomplete: {} of {} bytes", status.offset, status.size)).into());
	}
	Ok(web::Json(status))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/world-uploads/{upload_id}",
	tag = "worlds",
	params(("id" = i64, Path, description = "Instance id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses((status = 204, description = "Upload cancelled"))
)]
#[delete("/instances/{id}/world-uploads/{upload_id}")]
pub async fn cancel_world_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
) -> ApiResult<HttpResponse> {
	let (id, upload_id) = path.into_inner();
	world_upload(&state, &user, id, &upload_id).await?;
	discard_upload(&state, &upload_id).await?;
	Ok(HttpResponse::NoContent().finish())
}

async fn world_upload(state: &AppState, user: &AuthUser, id: InstanceId, upload_id: &str) -> ApiResult<UploadMeta> {
	require_instance_perm(state, user, id, Permission::FILES_WRITE).await?;
	let meta = read_upload_meta(state, upload_id).await?;
	if meta.world != Some(id) {
		return Err(CommonError::NotFound("upload does not exist".into()).into());
	}
	Ok(meta)
}
