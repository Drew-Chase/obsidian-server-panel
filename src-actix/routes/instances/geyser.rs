use actix_web::{HttpResponse, delete, get, put, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_content::GeyserSetup;
use obsidian_instances::GeyserStatus;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/geyser",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Whether Geyser and Floodgate can run here, are installed, and the UDP port Bedrock players join on", body = GeyserStatus),
		(status = 403, description = "Missing console.read permission"),
	)
)]
#[get("/instances/{id}/geyser")]
pub async fn geyser_status(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<GeyserStatus>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONSOLE_READ).await?;
	Ok(web::Json(state.instances.geyser_status(id).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/geyser",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = GeyserSetup,
	responses(
		(status = 200, description = "Geyser's port is reserved and Geyser, plus Floodgate when asked, is installed from Modrinth. A restart applies it", body = GeyserStatus),
		(status = 400, description = "Geyser has no build for this server type, or the port is not valid"),
		(status = 403, description = "Missing settings.edit or content.install permission"),
		(status = 404, description = "Modrinth has no build for this server"),
		(status = 409, description = "The port is taken, or a required dependency has no build for this server"),
	)
)]
#[put("/instances/{id}/geyser")]
pub async fn setup_geyser(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(setup): web::Json<GeyserSetup>,
) -> ApiResult<web::Json<GeyserStatus>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT | Permission::CONTENT_INSTALL).await?;
	let status = state.content.setup_geyser(&state.instances, id, &setup, Some(user.id)).await?;
	let details = match &status.port {
		Some(port) => format!("Set up Geyser for Bedrock players on UDP port {}", port.port),
		None => "Set up Geyser for Bedrock players".to_owned(),
	};
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceUpdate).details(details));
	Ok(web::Json(status))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/geyser",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 204, description = "Geyser's port is released. The plugins stay until they are removed from the Content tab"),
		(status = 403, description = "Missing settings.edit permission"),
	)
)]
#[delete("/instances/{id}/geyser")]
pub async fn remove_geyser(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	state.instances.release_geyser_port(id).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceUpdate).details("Released Geyser's Bedrock port"));
	Ok(HttpResponse::NoContent().finish())
}
