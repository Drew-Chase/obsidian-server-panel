use actix_web::{HttpRequest, HttpResponse, web};
use obsidian_auth::SessionInfo;
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::EnrollingUser;
use crate::error::ApiResult;
use crate::routes::auth::support::session_token;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct SignedOut {
	pub signed_out: u64,
}

#[utoipa::path(
	get,
	path = "/api/v1/account/sessions",
	tag = "account",
	responses((status = 200, description = "Browsers signed in to this account, the current one first", body = Vec<SessionInfo>))
)]
pub async fn list_sessions(state: web::Data<AppState>, req: HttpRequest, user: EnrollingUser) -> ApiResult<HttpResponse> {
	let current = session_token(&req);
	Ok(HttpResponse::Ok().json(state.auth.list_sessions(user.id, current.as_deref()).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/sessions",
	tag = "account",
	responses((status = 200, description = "Every other session signed out", body = SignedOut))
)]
pub async fn revoke_other_sessions(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: EnrollingUser,
) -> ApiResult<HttpResponse> {
	let keep = session_token(&req);
	let signed_out = state.auth.revoke_other_sessions(user.id, keep.as_deref()).await?;
	crate::ws::access_changed(&state.bus, user.id);
	Ok(HttpResponse::Ok().json(SignedOut { signed_out }))
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/sessions/{id}",
	tag = "account",
	params(("id" = i64, Path, description = "Session id")),
	responses((status = 204, description = "Session signed out"), (status = 404, description = "No such session"))
)]
pub async fn revoke_session(
	state: web::Data<AppState>,
	user: EnrollingUser,
	id: web::Path<i64>,
) -> ApiResult<HttpResponse> {
	state.auth.revoke_session(user.id, id.into_inner()).await?;
	crate::ws::access_changed(&state.bus, user.id);
	Ok(HttpResponse::NoContent().finish())
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/account/sessions")
			.route(web::get().to(list_sessions))
			.route(web::delete().to(revoke_other_sessions)),
	)
	.service(web::resource("/account/sessions/{id}").route(web::delete().to(revoke_session)));
}
