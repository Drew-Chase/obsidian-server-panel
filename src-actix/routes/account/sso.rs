use actix_web::{HttpRequest, HttpResponse, web};
use obsidian_auth::{SsoIdentityInfo, SsoIntent};
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::routes::auth::sso::begin;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct SsoRedirect {
	/// Open it in this browser; the provider sends the user back to Account.
	pub url: String,
}

#[utoipa::path(
	get,
	path = "/api/v1/account/sso",
	tag = "account",
	responses((status = 200, description = "Single sign-on accounts connected to this account", body = Vec<SsoIdentityInfo>))
)]
pub async fn list_identities(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.auth.sso_identities(user.id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/sso",
	tag = "account",
	responses(
		(status = 200, description = "Where to send the browser to connect the provider; a cookie ties the trip to this browser", body = SsoRedirect),
		(status = 400, description = "Single sign-on is off, or the panel has no public URL"),
		(status = 409, description = "Already connected, or the page is not open at the public URL")
	)
)]
pub async fn connect(state: web::Data<AppState>, req: HttpRequest, user: AuthUser) -> ApiResult<HttpResponse> {
	let (start, cookie) = begin(&state, &req, SsoIntent::Link { user_id: user.id }).await?;
	Ok(HttpResponse::Ok().cookie(cookie).json(SsoRedirect { url: start.url }))
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/sso/{id}",
	tag = "account",
	params(("id" = i64, Path, description = "Connection id")),
	responses(
		(status = 204, description = "Disconnected"),
		(status = 404, description = "Unknown connection"),
		(status = 409, description = "It is the account's only way to sign in; set a password first")
	)
)]
pub async fn disconnect(state: web::Data<AppState>, user: AuthUser, id: web::Path<i64>) -> ApiResult<HttpResponse> {
	state.auth.unlink_sso(user.id, id.into_inner()).await?;
	Ok(HttpResponse::NoContent().finish())
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/account/sso")
			.route(web::get().to(list_identities))
			.route(web::post().to(connect)),
	)
	.service(web::resource("/account/sso/{id}").route(web::delete().to(disconnect)));
}
