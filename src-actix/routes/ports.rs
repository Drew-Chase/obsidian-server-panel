use actix_web::{get, put, web};
use obsidian_auth::Permission;
use obsidian_common::{InstanceId, UserId};
use obsidian_instances::{PortMove, PortOverview, PortRange, UserPortRange};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

use crate::auth::{AuthUser, Provisioner, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(my_ports)
		.service(instance_ports)
		.service(port_ranges)
		.service(user_ports)
		.service(set_port_range);
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PortRangeUpdate {
	/// None removes the range, so the user's servers pick from 25565 upward again.
	pub range: Option<PortRange>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PortRangeChange {
	pub overview: PortOverview,
	/// Server and map ports that were outside the new range.
	pub moved: Vec<PortMove>,
}

#[utoipa::path(
	get,
	path = "/api/v1/ports",
	tag = "ports",
	responses((status = 200, description = "Your port range, the ports in use and the free ones", body = PortOverview))
)]
#[get("/ports")]
pub async fn my_ports(state: web::Data<AppState>, user: AuthUser) -> ApiResult<web::Json<PortOverview>> {
	let overview = state.instances.port_overview(user.id).await?;
	let admin = user.is_admin;
	Ok(web::Json(overview.hide_servers(|used| admin || used.owned)))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/ports",
	tag = "ports",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The port range of the server's owner, the ports in use and the free ones", body = PortOverview),
		(status = 403, description = "Missing settings.edit permission"),
	)
)]
#[get("/instances/{id}/ports")]
pub async fn instance_ports(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<PortOverview>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let owner = state.instances.get(id).await?.owner_id;
	let overview = state.instances.port_overview(owner).await?;
	let (admin, is_owner) = (user.is_admin, user.id == owner);
	Ok(web::Json(overview.hide_servers(|used| admin || used.instance_id == Some(id) || (is_owner && used.owned))))
}

#[utoipa::path(
	get,
	path = "/api/v1/port-ranges",
	tag = "ports",
	responses(
		(status = 200, description = "Every user with a port range", body = Vec<UserPortRange>),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[get("/port-ranges")]
pub async fn port_ranges(state: web::Data<AppState>, _by: Provisioner) -> ApiResult<web::Json<Vec<UserPortRange>>> {
	Ok(web::Json(state.instances.port_ranges().await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/users/{id}/ports",
	tag = "ports",
	params(("id" = i64, Path, description = "User id")),
	responses(
		(status = 200, description = "The user's port range, the ports in use and the free ones", body = PortOverview),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[get("/users/{id}/ports")]
pub async fn user_ports(state: web::Data<AppState>, _by: Provisioner, path: web::Path<UserId>) -> ApiResult<web::Json<PortOverview>> {
	Ok(web::Json(state.instances.port_overview(path.into_inner()).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/users/{id}/port-range",
	tag = "ports",
	params(("id" = i64, Path, description = "User id")),
	request_body = PortRangeUpdate,
	responses(
		(status = 200, description = "Range stored; the user's servers and maps outside it were given ports inside it", body = PortRangeChange),
		(status = 400, description = "Not a valid range"),
		(status = 403, description = "Administrator or service token only"),
		(status = 409, description = "The range overlaps another user's, has too few free ports, or is set by OBSIDIAN_PORT_RANGES"),
	)
)]
#[put("/users/{id}/port-range")]
pub async fn set_port_range(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<UserId>,
	web::Json(update): web::Json<PortRangeUpdate>,
) -> ApiResult<web::Json<PortRangeChange>> {
	let user = path.into_inner();
	let moved = state.instances.set_port_range(user, update.range).await?;
	let details = json!({ "by": by.label(), "user": user, "range": update.range, "moved": moved.len() }).to_string();
	state.auth.record_event(by.user_id(), "port_range_changed", None, Some(&details)).await?;
	let overview = state.instances.port_overview(user).await?;
	Ok(web::Json(PortRangeChange { overview, moved }))
}
