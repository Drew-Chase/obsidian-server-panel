use std::collections::BTreeSet;

use actix_web::{HttpResponse, get, put, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_instances::{LinkRequest, LinkedProxy, ProxyNetwork};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct ProxyInfo {
	/// Set when the instance is a proxy: its linked servers and the forwarding they share.
	pub network: Option<ProxyNetwork>,
	/// Set when the instance is a game server linked to a proxy.
	pub linked_to: Option<LinkedProxy>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetLinksRequest {
	pub links: Vec<LinkRequest>,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/proxy",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	responses((status = 200, description = "The proxy's linked servers, or the proxy a server is linked to", body = ProxyInfo))
)]
#[get("/instances/{id}/proxy")]
pub async fn proxy_info(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	let instance = state.instances.get(id).await?;
	let info = if instance.loader.is_proxy() {
		ProxyInfo { network: Some(state.instances.proxy_network(id).await?), linked_to: None }
	} else {
		ProxyInfo { network: None, linked_to: state.instances.linked_proxy(id).await? }
	};
	Ok(HttpResponse::Ok().json(info))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/proxy/links",
	tag = "instances",
	params(("id" = i64, Path, description = "Proxy instance id")),
	request_body = SetLinksRequest,
	responses(
		(status = 200, description = "Links saved; the proxy and the servers apply them on their next start", body = ProxyNetwork),
		(status = 400, description = "The instance is not a proxy, or a server cannot be linked"),
		(status = 403, description = "Missing settings.edit on the proxy or on a server being linked or unlinked"),
		(status = 409, description = "A server is already linked to another proxy")
	)
)]
#[put("/instances/{id}/proxy/links")]
pub async fn set_proxy_links(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<SetLinksRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let links = body.into_inner().links;
	let before: BTreeSet<InstanceId> = state.instances.proxy_link_ids(id).await?.into_iter().collect();
	let after: BTreeSet<InstanceId> = links.iter().map(|link| link.server_id).collect();
	for server in before.symmetric_difference(&after) {
		require_instance_perm(&state, &user, *server, Permission::SETTINGS_EDIT).await?;
	}
	let network = state.instances.set_proxy_links(id, links).await?;
	let names: Vec<&str> = network.servers.iter().map(|server| server.server_name.as_str()).collect();
	let details = if names.is_empty() { "Removed every linked server".to_owned() } else { format!("Linked {}", names.join(", ")) };
	state.activity.record(NewActivity::new(id, user.actor(), Action::SettingsProxy).details(details));
	Ok(HttpResponse::Ok().json(network))
}
