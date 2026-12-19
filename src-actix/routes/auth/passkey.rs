use actix_web::{HttpRequest, HttpResponse, web};
use obsidian_auth::{PublicKeyCredential, RelyingParty};
use obsidian_common::CommonError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::login::{LoginResponse, signed_in};
use super::support::{client, client_ip};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct PasskeyPrompt {
	/// Send it back unchanged with the browser's answer. A prompt expires after five minutes and works once.
	pub ceremony: String,
	/// WebAuthn `PublicKeyCredentialRequestOptions` or `PublicKeyCredentialCreationOptions` in their JSON form, with binary
	/// fields as base64url.
	#[schema(value_type = Object)]
	pub options: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PasskeySignInRequest {
	pub ceremony: String,
	/// The `PublicKeyCredential` from `navigator.credentials.get`, in its JSON form.
	#[schema(value_type = Object)]
	pub credential: PublicKeyCredential,
}

/// Passkeys are bound to the public URL's domain, and browsers allow them only over HTTPS.
pub fn relying_party(state: &AppState) -> ApiResult<RelyingParty> {
	state
		.public_url
		.get()
		.as_deref()
		.and_then(RelyingParty::from_public_url)
		.ok_or_else(|| {
			CommonError::Invalid("passkeys need an HTTPS public URL with a domain name, set it in Settings".into()).into()
		})
}

pub fn prompt(ceremony: String, options: impl Serialize) -> ApiResult<PasskeyPrompt> {
	Ok(PasskeyPrompt { ceremony, options: serde_json::to_value(options).map_err(CommonError::from)? })
}

#[utoipa::path(
	post,
	path = "/api/v1/auth/passkey/options",
	tag = "auth",
	responses(
		(status = 200, description = "A passkey prompt for any passkey registered with the panel", body = PasskeyPrompt),
		(status = 400, description = "The public URL is not HTTPS on a domain name, so passkeys are off"),
		(status = 429, description = "Too many prompts")
	)
)]
pub async fn sign_in_options(state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	let rp = relying_party(&state)?;
	let (ceremony, options) = state.auth.begin_passkey_sign_in(&rp).await?;
	Ok(HttpResponse::Ok().json(prompt(ceremony, options.public_key)?))
}

#[utoipa::path(
	post,
	path = "/api/v1/auth/passkey",
	tag = "auth",
	request_body = PasskeySignInRequest,
	responses(
		(status = 200, description = "Signed in; the session cookie is set", body = LoginResponse),
		(status = 401, description = "The passkey is unknown, the prompt expired or the answer did not verify"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn sign_in(
	state: web::Data<AppState>,
	req: HttpRequest,
	body: web::Json<PasskeySignInRequest>,
) -> ApiResult<HttpResponse> {
	if !client_ip(&req).is_some_and(|ip| state.login_limiter.allow(ip)) {
		return Err(ApiError::TooManyRequests);
	}
	let rp = relying_party(&state)?;
	let (session_token, user) = state
		.auth
		.finish_passkey_sign_in(&rp, &body.ceremony, &body.credential, &client(&req))
		.await?;
	Ok(signed_in(&state, &req, session_token, user))
}
