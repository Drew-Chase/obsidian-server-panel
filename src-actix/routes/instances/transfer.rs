use actix_web::{HttpResponse, post, web};
use obsidian_auth::Role;
use obsidian_common::{CommonError, InstanceId};
use serde::Deserialize;
use serde_json::json;
use utoipa::ToSchema;

use crate::auth::{AuthUser, refuse_limited_token};
use crate::error::ApiResult;
use crate::routes::members::store::user_by_name;
use crate::state::AppState;

const NOTIFICATION_KIND: &str = "instance.transfer";

#[derive(Debug, Deserialize, ToSchema)]
pub struct TransferRequest {
	/// Panel username of the new owner.
	pub username: String,
	/// Preset role the previous owner keeps on the server. Omit to remove their access.
	#[serde(default)]
	pub keep_access_as: Option<String>,
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/transfer",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = TransferRequest,
	responses(
		(status = 204, description = "Ownership transferred"),
		(status = 400, description = "Unknown role"),
		(status = 403, description = "Only the owner or an administrator may transfer a server"),
		(status = 404, description = "Instance or user not found"),
		(status = 409, description = "The user already owns the server, has reached their instance limit, or the owner changed meanwhile"),
	)
)]
#[post("/instances/{id}/transfer")]
pub async fn transfer_instance(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<TransferRequest>,
) -> ApiResult<HttpResponse> {
	refuse_limited_token(&user, "transfer a server")?;
	let id = path.into_inner();
	let instance = state.instances.get(id).await?;
	if instance.owner_id != user.id && !user.is_admin {
		return Err(CommonError::Forbidden("only the owner can transfer this server".into()).into());
	}
	if !user.is_admin {
		super::crud::ensure_not_suspended(&state, id).await?;
	}
	let keep_as = body
		.keep_access_as
		.as_deref()
		.map(|name| Role::parse(name).ok_or_else(|| CommonError::Invalid(format!("unknown role {name}"))))
		.transpose()?;
	let target = user_by_name(state.db.pool(), body.username.trim())
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("user {}", body.username.trim())))?;

	let previous_owner = instance.owner_id;
	state.instances.transfer(id, previous_owner, target.id, keep_as).await?;

	crate::ws::access_changed(&state.bus, target.id);
	crate::ws::access_changed(&state.bus, previous_owner);
	let details = json!({ "instance": id, "from": previous_owner, "to": target.id }).to_string();
	if let Err(error) = state.auth.record_event(Some(user.id), "instance_transferred", None, Some(&details)).await {
		tracing::warn!(%error, instance = id, "could not record the transfer");
	}
	notify(&state, &instance.name, &user.username, target.id, previous_owner).await;
	Ok(HttpResponse::NoContent().finish())
}

async fn notify(state: &AppState, name: &str, actor: &str, new_owner: i64, previous_owner: i64) {
	let received = format!("{actor} made you the owner of \"{name}\". It now counts toward your instance limit.");
	let lost = format!("\"{name}\" was transferred to a new owner by {actor}.");
	for (user, title, body) in [
		(new_owner, "You now own a server", received),
		(previous_owner, "A server was transferred", lost),
	] {
		if let Err(error) = state.auth.notify(user, NOTIFICATION_KIND, title, &body).await {
			tracing::warn!(%error, user, "could not send the transfer notification");
		}
	}
}
