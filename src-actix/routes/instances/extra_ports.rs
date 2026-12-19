use actix_web::{HttpResponse, delete, get, patch, post, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_instances::{ExtraPort, ExtraPortUpdate, NewExtraPort};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/extra-ports",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Named TCP and UDP ports the server reserved for its mods and plugins", body = Vec<ExtraPort>),
		(status = 403, description = "Missing console.read permission"),
	)
)]
#[get("/instances/{id}/extra-ports")]
pub async fn list_extra_ports(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<Vec<ExtraPort>>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONSOLE_READ).await?;
	Ok(web::Json(state.instances.extra_ports(id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/extra-ports",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = NewExtraPort,
	responses(
		(status = 201, description = "Port reserved; it is forwarded while the server runs when UPnP is on", body = ExtraPort),
		(status = 400, description = "Not a valid name or port, or outside the owner's port range"),
		(status = 403, description = "Missing settings.edit permission"),
		(status = 409, description = "The port is taken, the name is used, or the server has the most extra ports allowed"),
	)
)]
#[post("/instances/{id}/extra-ports")]
pub async fn add_extra_port(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(new): web::Json<NewExtraPort>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let port = state.instances.add_extra_port(id, new).await?;
	record(&state, &user, id, "Reserved the extra port", &port);
	Ok(HttpResponse::Created().json(port))
}

#[utoipa::path(
	patch,
	path = "/api/v1/instances/{id}/extra-ports/{port}",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id"), ("port" = i64, Path, description = "Extra port id")),
	request_body = ExtraPortUpdate,
	responses(
		(status = 200, description = "Port updated; a moved port keeps its old number if the move is refused", body = ExtraPort),
		(status = 400, description = "Not a valid name or port, or outside the owner's port range"),
		(status = 403, description = "Missing settings.edit permission"),
		(status = 404, description = "No such extra port on this server"),
		(status = 409, description = "The port is taken or the name is used"),
	)
)]
#[patch("/instances/{id}/extra-ports/{port}")]
pub async fn update_extra_port(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
	web::Json(update): web::Json<ExtraPortUpdate>,
) -> ApiResult<web::Json<ExtraPort>> {
	let (id, port_id) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let port = state.instances.update_extra_port(id, port_id, update).await?;
	record(&state, &user, id, "Changed the extra port", &port);
	Ok(web::Json(port))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/extra-ports/{port}",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id"), ("port" = i64, Path, description = "Extra port id")),
	responses(
		(status = 204, description = "Port released and its UPnP mapping removed"),
		(status = 403, description = "Missing settings.edit permission"),
		(status = 404, description = "No such extra port on this server"),
	)
)]
#[delete("/instances/{id}/extra-ports/{port}")]
pub async fn remove_extra_port(state: web::Data<AppState>, user: AuthUser, path: web::Path<(InstanceId, i64)>) -> ApiResult<HttpResponse> {
	let (id, port_id) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let port = state.instances.extra_port(id, port_id).await?;
	state.instances.remove_extra_port(id, port_id).await?;
	record(&state, &user, id, "Released the extra port", &port);
	Ok(HttpResponse::NoContent().finish())
}

fn record(state: &AppState, user: &AuthUser, id: InstanceId, what: &str, port: &ExtraPort) {
	let details = format!("{what} {} ({} {})", port.name, port.protocol.label(), port.port);
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceUpdate).details(details));
}
