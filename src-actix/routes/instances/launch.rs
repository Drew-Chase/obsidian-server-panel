use actix_web::{HttpResponse, post, web};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;

use super::dto::{LaunchPreview, LaunchPreviewRequest};
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/launch-preview",
	tag = "instances",
	request_body = LaunchPreviewRequest,
	responses(
		(status = 200, description = "The command line the server would start with", body = LaunchPreview),
		(status = 400, description = "The arguments have an unclosed quote")
	)
)]
#[post("/instances/{id}/launch-preview")]
pub async fn launch_preview(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<LaunchPreviewRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let body = body.into_inner();
	let command = state
		.instances
		.launch_preview(id, &body.jvm_args, &body.minecraft_args, body.memory_min_mb, body.memory_max_mb)
		.await?;
	Ok(HttpResponse::Ok().json(LaunchPreview { command }))
}
