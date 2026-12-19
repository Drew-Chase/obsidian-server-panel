use actix_web::{HttpResponse, web};
use obsidian_auth::SshKeyInfo;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewSshKeyRequest {
	/// Falls back to the comment inside the key when empty.
	#[serde(default)]
	pub name: String,
	/// One line in OpenSSH format, such as the contents of `id_ed25519.pub`.
	pub public_key: String,
}

#[utoipa::path(
	get,
	path = "/api/v1/account/ssh-keys",
	tag = "account",
	responses((status = 200, description = "Public keys that can sign in over SFTP", body = Vec<SshKeyInfo>))
)]
pub async fn list_ssh_keys(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.auth.list_ssh_keys(user.id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/ssh-keys",
	tag = "account",
	request_body = NewSshKeyRequest,
	responses(
		(status = 201, description = "Key added", body = SshKeyInfo),
		(status = 400, description = "Not a usable OpenSSH public key"),
		(status = 409, description = "The key is already added")
	)
)]
pub async fn add_ssh_key(
	state: web::Data<AppState>,
	user: AuthUser,
	body: web::Json<NewSshKeyRequest>,
) -> ApiResult<HttpResponse> {
	let key = state.auth.add_ssh_key(user.id, &body.name, &body.public_key).await?;
	Ok(HttpResponse::Created().json(key))
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/ssh-keys/{id}",
	tag = "account",
	params(("id" = i64, Path, description = "Key id")),
	responses((status = 204, description = "Key removed; open SFTP connections that used it close"), (status = 404, description = "Unknown key"))
)]
pub async fn delete_ssh_key(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<i64>,
) -> ApiResult<HttpResponse> {
	state.auth.delete_ssh_key(user.id, id.into_inner()).await?;
	Ok(HttpResponse::NoContent().finish())
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/account/ssh-keys")
			.route(web::get().to(list_ssh_keys))
			.route(web::post().to(add_ssh_key)),
	)
	.service(web::resource("/account/ssh-keys/{id}").route(web::delete().to(delete_ssh_key)));
}
