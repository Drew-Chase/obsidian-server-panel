use actix_web::{get, post, put, web};
use obsidian_activity::Action;
use obsidian_auth::Permission;
use obsidian_content::{ContentSettings, ContentUpdate, InstalledContent, StagedReport};
use serde::Deserialize;
use utoipa::ToSchema;

use super::content::record_content;
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(content_settings)
		.service(save_content_settings)
		.service(apply_staged_content)
		.service(content_updates)
		.service(update_all_content)
		.service(update_content)
		.service(undo_content_update)
		.service(pin_content);
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateRequest {
	pub version_id: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PinRequest {
	pub pinned: bool,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/content/settings",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "How updates are chosen for this instance", body = ContentSettings),
		(status = 403, description = "Missing files.read permission"),
	)
)]
#[get("/instances/{id}/content/settings")]
pub async fn content_settings(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
) -> ApiResult<web::Json<ContentSettings>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	Ok(web::Json(state.content.settings(id).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/content/settings",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ContentSettings,
	responses(
		(status = 200, description = "Saved update settings", body = ContentSettings),
		(status = 403, description = "Missing content.install permission"),
	)
)]
#[put("/instances/{id}/content/settings")]
pub async fn save_content_settings(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
	web::Json(settings): web::Json<ContentSettings>,
) -> ApiResult<web::Json<ContentSettings>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	Ok(web::Json(state.content.set_settings(id, settings).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/content/staged/apply",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Staged updates and undos were applied to the stopped server", body = StagedReport),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "The server is running; staged changes apply when it next starts"),
	)
)]
#[post("/instances/{id}/content/staged/apply")]
pub async fn apply_staged_content(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
) -> ApiResult<web::Json<StagedReport>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	Ok(web::Json(state.content.apply_staged_now(id).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/content/updates",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Unpinned items with a newer build on the instance's release channel", body = Vec<ContentUpdate>),
		(status = 403, description = "Missing files.read permission"),
	)
)]
#[get("/instances/{id}/content/updates")]
pub async fn content_updates(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
) -> ApiResult<web::Json<Vec<ContentUpdate>>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	Ok(web::Json(state.content.updates(id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/content/updates",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Every item that was updated, or staged until the next start while the server runs", body = Vec<InstalledContent>),
		(status = 403, description = "Missing content.install permission"),
	)
)]
#[post("/instances/{id}/content/updates")]
pub async fn update_all_content(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
) -> ApiResult<web::Json<Vec<InstalledContent>>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let updated = state.content.update_all(id, Some(user.id)).await?;
	for item in &updated {
		record_content(&state, &user, id, Action::ContentUpdate, item);
	}
	Ok(web::Json(updated))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/content/{mod_id}/update",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("mod_id" = i64, Path, description = "Installed content id"),
	),
	request_body = UpdateRequest,
	responses(
		(status = 200, description = "Updated content, or the update staged until the next start while the server runs", body = InstalledContent),
		(status = 400, description = "Content is not linked to a platform"),
		(status = 403, description = "Missing content.install permission"),
		(status = 404, description = "Not installed"),
	)
)]
#[post("/instances/{id}/content/{mod_id}/update")]
pub async fn update_content(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(i64, i64)>,
	web::Json(request): web::Json<UpdateRequest>,
) -> ApiResult<web::Json<InstalledContent>> {
	let (id, mod_id) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let updated = state.content.apply_update(id, mod_id, &request.version_id, Some(user.id)).await?;
	record_content(&state, &user, id, Action::ContentUpdate, &updated);
	Ok(web::Json(updated))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/content/{mod_id}/undo",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("mod_id" = i64, Path, description = "Installed content id"),
	),
	responses(
		(status = 200, description = "A staged change was cancelled, or the last update was rolled back (staged while the server runs)", body = InstalledContent),
		(status = 403, description = "Missing content.install permission"),
		(status = 404, description = "Not installed"),
		(status = 409, description = "There is nothing to undo"),
	)
)]
#[post("/instances/{id}/content/{mod_id}/undo")]
pub async fn undo_content_update(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(i64, i64)>,
) -> ApiResult<web::Json<InstalledContent>> {
	let (id, mod_id) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	Ok(web::Json(state.content.undo(id, mod_id).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/content/{mod_id}/pin",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("mod_id" = i64, Path, description = "Installed content id"),
	),
	request_body = PinRequest,
	responses(
		(status = 200, description = "Pinned items keep their version until switched by hand", body = InstalledContent),
		(status = 403, description = "Missing content.install permission"),
		(status = 404, description = "Not installed"),
	)
)]
#[put("/instances/{id}/content/{mod_id}/pin")]
pub async fn pin_content(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(i64, i64)>,
	web::Json(request): web::Json<PinRequest>,
) -> ApiResult<web::Json<InstalledContent>> {
	let (id, mod_id) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	Ok(web::Json(state.content.set_pinned(id, mod_id, request.pinned).await?))
}
