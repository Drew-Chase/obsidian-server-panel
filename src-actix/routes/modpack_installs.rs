use std::sync::Arc;

use actix_multipart::Multipart;
use actix_web::{HttpResponse, delete, get, post, web};
use futures_util::TryStreamExt;
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_content::UnfinishedInstall;
use serde::Deserialize;
use serde_json::json;
use utoipa::ToSchema;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

const MAX_UPLOAD_BYTES: usize = 512 << 20;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_installs)
		.service(resume_install)
		.service(supply_file)
		.service(forget_install);
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ResumeRequest {
	/// Keys of the missing files to download again. Every missing file when left out.
	#[serde(default)]
	pub files: Option<Vec<String>>,
}

#[utoipa::path(
	get,
	path = "/api/v1/modpacks/installs",
	tag = "content",
	responses(
		(status = 200, description = "Modpack installs that stopped early or left files missing, on servers where the caller may install content", body = [UnfinishedInstall]),
		(status = 401, description = "Authentication required"),
	)
)]
#[get("/modpacks/installs")]
pub async fn list_installs(state: web::Data<AppState>, user: AuthUser) -> ApiResult<web::Json<Vec<UnfinishedInstall>>> {
	let mut visible = Vec::new();
	for install in state.content.unfinished_installs().await? {
		let granted = state.auth.instance_permission(&user, install.instance_id).await?;
		if granted.contains(Permission::CONTENT_INSTALL) {
			visible.push(install);
		}
	}
	Ok(web::Json(visible))
}

#[utoipa::path(
	post,
	path = "/api/v1/modpacks/installs/{id}/resume",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ResumeRequest,
	responses(
		(status = 202, description = "Resume started as a 'modpack.resume' task; returns {task_id}"),
		(status = 403, description = "Missing content.install permission"),
		(status = 404, description = "The server has no unfinished modpack install"),
		(status = 409, description = "The install is already running, or it cannot be resumed"),
	)
)]
#[post("/modpacks/installs/{id}/resume")]
pub async fn resume_install(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: Option<web::Json<ResumeRequest>>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let files = body.and_then(|body| body.into_inner().files);
	let task_id = state
		.content
		.resume_install(Arc::clone(&state.instances), user.id, id, files)
		.await?;
	Ok(HttpResponse::Accepted().json(json!({ "task_id": task_id })))
}

#[utoipa::path(
	post,
	path = "/api/v1/modpacks/installs/{id}/files/{key}",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("key" = String, Path, description = "Key of the missing file"),
	),
	request_body(content = String, content_type = "multipart/form-data"),
	responses(
		(status = 200, description = "The file is in place. Returns the install with the files still missing, or null once nothing is left", body = Option<UnfinishedInstall>),
		(status = 400, description = "Missing file, or a file whose checksum differs from the one the modpack lists"),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "The install is running"),
	)
)]
#[post("/modpacks/installs/{id}/files/{key}")]
pub async fn supply_file(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	mut payload: Multipart,
) -> ApiResult<web::Json<Option<UnfinishedInstall>>> {
	let (id, key) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	while let Some(mut field) = payload.try_next().await.map_err(invalid_upload)? {
		let Some(name) = field
			.content_disposition()
			.and_then(|disposition| disposition.get_filename())
			.map(str::to_owned)
		else {
			continue;
		};
		let mut bytes = Vec::new();
		while let Some(chunk) = field.try_next().await.map_err(invalid_upload)? {
			if bytes.len() + chunk.len() > MAX_UPLOAD_BYTES {
				return Err(CommonError::Invalid("file exceeds the upload limit".into()).into());
			}
			bytes.extend_from_slice(&chunk);
		}
		let remaining = state.content.supply_install_file(id, &key, &name, bytes).await?;
		return Ok(web::Json(remaining));
	}
	Err(CommonError::Invalid("upload contains no file".into()).into())
}

#[utoipa::path(
	delete,
	path = "/api/v1/modpacks/installs/{id}",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 204, description = "The install is no longer tracked; the server is kept as it is"),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "The install is running"),
	)
)]
#[delete("/modpacks/installs/{id}")]
pub async fn forget_install(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	state.content.forget_install(id).await?;
	Ok(HttpResponse::NoContent().finish())
}

fn invalid_upload(error: actix_multipart::MultipartError) -> CommonError {
	CommonError::Invalid(format!("malformed upload: {error}"))
}
