use std::sync::Arc;

use actix_web::{HttpResponse, post, web};
use obsidian_content::{ModpackRequest, ServerPackRequest};
use serde_json::json;

use crate::auth::AuthUser;
use crate::routes::activity::record_created_by_task;
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(install_modpack).service(prepare_server_pack);
}

#[utoipa::path(
	post,
	path = "/api/v1/modpacks/install",
	tag = "content",
	request_body = ModpackRequest,
	responses(
		(status = 202, description = "Modpack install started; returns {task_id} and progress is published on the tasks topic"),
		(status = 401, description = "Authentication required"),
	)
)]
#[post("/modpacks/install")]
pub async fn install_modpack(
	state: web::Data<AppState>,
	user: AuthUser,
	web::Json(request): web::Json<ModpackRequest>,
) -> ApiResult<HttpResponse> {
	let audit = request.script_ack.as_ref().map(|digest| {
		json!({ "project_id": request.project_id, "version_id": request.version_id, "digest": digest }).to_string()
	});
	let task_id = state
		.content
		.start_modpack(Arc::clone(&state.instances), user.id, request)?;
	record_created_by_task(&state, task_id, user.actor(), "Installed from a modpack".into());
	if let Some(details) = audit {
		state
			.auth
			.record_event(Some(user.id), "server_script_acknowledged", None, Some(&details))
			.await?;
	}
	Ok(HttpResponse::Accepted().json(json!({ "task_id": task_id })))
}

#[utoipa::path(
	post,
	path = "/api/v1/modpacks/server-pack/prepare",
	tag = "content",
	request_body = ServerPackRequest,
	responses(
		(status = 202, description = "Server pack check started; returns {task_id}. The task result carries prepared_id, bootstrap and the install script report"),
		(status = 401, description = "Authentication required"),
	)
)]
#[post("/modpacks/server-pack/prepare")]
pub async fn prepare_server_pack(
	state: web::Data<AppState>,
	user: AuthUser,
	web::Json(request): web::Json<ServerPackRequest>,
) -> ApiResult<HttpResponse> {
	let task_id = state.content.start_server_pack_prepare(user.id, request)?;
	Ok(HttpResponse::Accepted().json(json!({ "task_id": task_id })))
}
