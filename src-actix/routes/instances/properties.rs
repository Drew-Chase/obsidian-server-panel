use std::collections::BTreeMap;

use actix_web::{HttpResponse, get, put, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_instances::redact_server_properties;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/properties",
	tag = "instances",
	responses((status = 200, description = "server.properties as key/value pairs", body = BTreeMap<String, String>))
)]
#[get("/instances/{id}/properties")]
pub async fn get_properties(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	Ok(HttpResponse::Ok().json(redact_server_properties(state.instances.properties(id).await?)))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/properties",
	tag = "instances",
	request_body = BTreeMap<String, String>,
	responses((status = 204, description = "server.properties saved; applies on next start"))
)]
#[put("/instances/{id}/properties")]
pub async fn set_properties(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<BTreeMap<String, String>>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let before = state.instances.properties(id).await?;
	state.instances.set_properties(id, body.into_inner()).await?;
	let after = state.instances.properties(id).await;
	let changed = after.map(|after| changed_keys(&before, &after)).unwrap_or_default();
	state.activity.record(NewActivity::new(id, user.actor(), Action::SettingsProperties).details(changed));
	Ok(HttpResponse::NoContent().finish())
}

fn changed_keys(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> String {
	let changed: Vec<&str> = after
		.iter()
		.filter(|(key, value)| before.get(*key) != Some(*value))
		.map(|(key, _)| key.as_str())
		.chain(before.keys().filter(|key| !after.contains_key(*key)).map(String::as_str))
		.collect();
	if changed.is_empty() { String::new() } else { format!("Changed {}", changed.join(", ")) }
}
