use std::sync::Arc;

use actix_web::{HttpResponse, delete, get, post, put, web};
use obsidian_common::CommonError;
use obsidian_content::{ImportAnalysis, ImportRequest};
use serde_json::json;

use super::files::uploads::{
	CreateUploadRequest, OffsetQuery, UploadMeta, UploadStatus, append_chunk, begin_upload, discard_upload, place_upload,
	read_upload_meta, upload_progress,
};
use crate::auth::AuthUser;
use crate::routes::activity::record_created_by_task;
use crate::error::ApiResult;
use crate::state::AppState;

const IMPORT_FILE: &str = "server.zip";

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(create_import)
		.service(discard_import)
		.service(create_import_upload)
		.service(import_upload_status)
		.service(import_upload_chunk)
		.service(finalize_import_upload)
		.service(cancel_import_upload)
		.service(analyze_import)
		.service(start_import);
}

#[utoipa::path(
	post,
	path = "/api/v1/imports",
	tag = "imports",
	responses((status = 201, description = "Import draft created; returns {draft_id}"))
)]
#[post("/imports")]
pub async fn create_import(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	let draft_id = state.content.create_import_draft(user.id).await?;
	Ok(HttpResponse::Created().json(json!({ "draft_id": draft_id })))
}

#[utoipa::path(
	delete,
	path = "/api/v1/imports/{draft}",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id")),
	responses((status = 204, description = "Draft discarded"))
)]
#[delete("/imports/{draft}")]
pub async fn discard_import(state: web::Data<AppState>, user: AuthUser, draft: web::Path<String>) -> ApiResult<HttpResponse> {
	state.content.discard_import(user.id, &draft).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/imports/{draft}/uploads",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id")),
	request_body = CreateUploadRequest,
	responses((status = 201, description = "Upload session created", body = UploadStatus))
)]
#[post("/imports/{draft}/uploads")]
pub async fn create_import_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	draft: web::Path<String>,
	body: web::Json<CreateUploadRequest>,
) -> ApiResult<HttpResponse> {
	let draft = draft.into_inner();
	state.content.import_draft_dir(user.id, &draft).await?;
	let meta = UploadMeta {
		instance: None,
		draft: Some(draft),
		world: None,
		path: IMPORT_FILE.to_owned(),
		size: body.size,
	};
	Ok(HttpResponse::Created().json(begin_upload(&state, meta).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/imports/{draft}/uploads/{upload_id}",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses((status = 200, description = "Upload progress", body = UploadStatus))
)]
#[get("/imports/{draft}/uploads/{upload_id}")]
pub async fn import_upload_status(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
) -> ApiResult<web::Json<UploadStatus>> {
	let (draft, upload_id) = path.into_inner();
	let meta = draft_upload(&state, &user, &draft, &upload_id).await?;
	Ok(web::Json(upload_progress(&state, upload_id, meta).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/imports/{draft}/uploads/{upload_id}",
	tag = "imports",
	params(
		("draft" = String, Path, description = "Import draft id"),
		("upload_id" = String, Path, description = "Upload session id"),
		("offset" = u64, Query, description = "Byte offset this chunk starts at; must equal the current offset"),
	),
	request_body(content = Vec<u8>, content_type = "application/octet-stream"),
	responses((status = 200, description = "Chunk stored", body = UploadStatus))
)]
#[put("/imports/{draft}/uploads/{upload_id}")]
pub async fn import_upload_chunk(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
	query: web::Query<OffsetQuery>,
	payload: web::Payload,
) -> ApiResult<web::Json<UploadStatus>> {
	let (draft, upload_id) = path.into_inner();
	let meta = draft_upload(&state, &user, &draft, &upload_id).await?;
	Ok(web::Json(append_chunk(&state, &upload_id, &meta, query.offset, payload).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/imports/{draft}/uploads/{upload_id}/finalize",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses((status = 200, description = "Zip stored in the draft", body = UploadStatus))
)]
#[post("/imports/{draft}/uploads/{upload_id}/finalize")]
pub async fn finalize_import_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
) -> ApiResult<web::Json<UploadStatus>> {
	let (draft, upload_id) = path.into_inner();
	let meta = draft_upload(&state, &user, &draft, &upload_id).await?;
	let target = state.content.import_zip_path(user.id, &draft).await?;
	Ok(web::Json(place_upload(&state, upload_id, meta, &target).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/imports/{draft}/uploads/{upload_id}",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id"), ("upload_id" = String, Path, description = "Upload session id")),
	responses((status = 204, description = "Upload cancelled"))
)]
#[delete("/imports/{draft}/uploads/{upload_id}")]
pub async fn cancel_import_upload(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(String, String)>,
) -> ApiResult<HttpResponse> {
	let (draft, upload_id) = path.into_inner();
	draft_upload(&state, &user, &draft, &upload_id).await?;
	discard_upload(&state, &upload_id).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/imports/{draft}/analyze",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id")),
	responses((status = 200, description = "What the uploaded zip contains", body = ImportAnalysis))
)]
#[post("/imports/{draft}/analyze")]
pub async fn analyze_import(
	state: web::Data<AppState>,
	user: AuthUser,
	draft: web::Path<String>,
) -> ApiResult<web::Json<ImportAnalysis>> {
	Ok(web::Json(state.content.analyze_import(user.id, &draft).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/imports/{draft}/create",
	tag = "imports",
	params(("draft" = String, Path, description = "Import draft id")),
	request_body = ImportRequest,
	responses((status = 202, description = "Import started; returns {task_id}"))
)]
#[post("/imports/{draft}/create")]
pub async fn start_import(
	state: web::Data<AppState>,
	user: AuthUser,
	draft: web::Path<String>,
	web::Json(request): web::Json<ImportRequest>,
) -> ApiResult<HttpResponse> {
	let draft = draft.into_inner();
	let audit = request
		.script_ack
		.as_ref()
		.map(|digest| json!({ "draft": draft, "digest": digest }).to_string());
	let task_id = state
		.content
		.start_import(Arc::clone(&state.instances), user.id, draft, request)?;
	record_created_by_task(&state, task_id, user.actor(), "Imported from a server zip".into());
	if let Some(details) = audit {
		state
			.auth
			.record_event(Some(user.id), "server_script_acknowledged", None, Some(&details))
			.await?;
	}
	Ok(HttpResponse::Accepted().json(json!({ "task_id": task_id })))
}

async fn draft_upload(state: &AppState, user: &AuthUser, draft: &str, upload_id: &str) -> ApiResult<UploadMeta> {
	state.content.import_draft_dir(user.id, draft).await?;
	let meta = read_upload_meta(state, upload_id).await?;
	if meta.draft.as_deref() != Some(draft) {
		return Err(CommonError::NotFound("upload does not exist".into()).into());
	}
	Ok(meta)
}
