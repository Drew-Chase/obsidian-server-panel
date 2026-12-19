use actix_web::{HttpResponse, web};
use obsidian_auth::{PasskeyInfo, RegisterPublicKeyCredential};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::routes::auth::passkey::{PasskeyPrompt, prompt, relying_party};
use crate::state::AppState;

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewPasskeyRequest {
	pub ceremony: String,
	/// Shown in the passkey list. Defaults to "Passkey".
	#[serde(default)]
	pub name: String,
	/// The `PublicKeyCredential` from `navigator.credentials.create`, in its JSON form.
	#[schema(value_type = Object)]
	pub credential: RegisterPublicKeyCredential,
}

#[utoipa::path(
	get,
	path = "/api/v1/account/passkeys",
	tag = "account",
	responses((status = 200, description = "Passkeys that can sign in to this account", body = Vec<PasskeyInfo>))
)]
pub async fn list_passkeys(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.auth.list_passkeys(user.id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/passkeys/options",
	tag = "account",
	responses(
		(status = 200, description = "A prompt that creates a passkey for this account", body = PasskeyPrompt),
		(status = 400, description = "Passkeys are off because the public URL is not HTTPS on a domain name, or the account has the most passkeys allowed")
	)
)]
pub async fn registration_options(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	let rp = relying_party(&state)?;
	let (ceremony, options) = state.auth.begin_passkey_registration(&rp, &user).await?;
	Ok(HttpResponse::Ok().json(prompt(ceremony, options.public_key)?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/passkeys",
	tag = "account",
	request_body = NewPasskeyRequest,
	responses(
		(status = 201, description = "Passkey added", body = PasskeyInfo),
		(status = 400, description = "The prompt expired or the answer did not verify"),
		(status = 409, description = "The passkey is already added")
	)
)]
pub async fn add_passkey(
	state: web::Data<AppState>,
	user: AuthUser,
	body: web::Json<NewPasskeyRequest>,
) -> ApiResult<HttpResponse> {
	let rp = relying_party(&state)?;
	let passkey = state
		.auth
		.finish_passkey_registration(&rp, user.id, &body.ceremony, &body.name, &body.credential)
		.await?;
	Ok(HttpResponse::Created().json(passkey))
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/passkeys/{id}",
	tag = "account",
	params(("id" = i64, Path, description = "Passkey id")),
	responses((status = 204, description = "Passkey removed"), (status = 404, description = "Unknown passkey"))
)]
pub async fn delete_passkey(state: web::Data<AppState>, user: AuthUser, id: web::Path<i64>) -> ApiResult<HttpResponse> {
	state.auth.delete_passkey(user.id, id.into_inner()).await?;
	Ok(HttpResponse::NoContent().finish())
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/account/passkeys")
			.route(web::get().to(list_passkeys))
			.route(web::post().to(add_passkey)),
	)
	.service(web::resource("/account/passkeys/options").route(web::post().to(registration_options)))
	.service(web::resource("/account/passkeys/{id}").route(web::delete().to(delete_passkey)));
}
