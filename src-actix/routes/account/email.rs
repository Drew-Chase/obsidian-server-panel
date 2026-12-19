use actix_web::{HttpRequest, HttpResponse, web};
use obsidian_auth::{EmailChange, UserProfile};
use obsidian_common::CommonError;
use serde::Deserialize;
use utoipa::ToSchema;

use super::totp::CodeRequest;
use crate::auth::AuthUser;
use crate::email;
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::rate_limit;
use crate::routes::auth::support::client_ip;
use crate::state::AppState;

const SEND_SECS_PER_REQUEST: u64 = 60;
const SEND_BURST: u32 = 5;

#[derive(Debug, Deserialize, ToSchema)]
pub struct EmailChangeRequest {
	pub password: String,
	/// Empty or null clears the address.
	pub email: Option<String>,
}

#[utoipa::path(
	patch,
	path = "/api/v1/account",
	tag = "account",
	request_body = EmailChangeRequest,
	responses(
		(status = 200, description = "Updated profile. When SMTP is configured a new address is emailed a code and shows as \
			`pending_email` until it is confirmed", body = UserProfile),
		(status = 400, description = "Password is incorrect or email is invalid"),
		(status = 409, description = "Another account uses the address"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn update_email(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: AuthUser,
	body: web::Json<EmailChangeRequest>,
) -> ApiResult<HttpResponse> {
	if !client_ip(&req).is_some_and(|ip| state.login_limiter.allow(ip)) {
		return Err(ApiError::TooManyRequests);
	}
	let can_verify = email::effective_smtp(&state).await?.is_some();
	let change = state
		.auth
		.update_email(user.id, &body.password, body.email.as_deref(), can_verify)
		.await?;
	if let EmailChange::VerificationRequired(verification) = change {
		email::send_email_verification(&state, &verification.to, &verification.code).await?;
	}
	Ok(HttpResponse::Ok().json(state.auth.profile(user.id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/email/verification",
	tag = "account",
	responses(
		(status = 204, description = "A confirmation code was emailed to the pending or unconfirmed address"),
		(status = 400, description = "SMTP is not configured, or there is no address to confirm"),
		(status = 409, description = "Another account has confirmed the address"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn send_verification(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	if email::effective_smtp(&state).await?.is_none() {
		return Err(CommonError::Invalid("confirming an email address requires SMTP to be configured".into()).into());
	}
	let verification = state.auth.request_email_verification(user.id).await?;
	email::send_email_verification(&state, &verification.to, &verification.code).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	delete,
	path = "/api/v1/account/email/verification",
	tag = "account",
	responses((status = 200, description = "The address change was cancelled", body = UserProfile))
)]
pub async fn cancel_verification(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	state.auth.cancel_email_change(user.id).await?;
	Ok(HttpResponse::Ok().json(state.auth.profile(user.id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/account/email/verify",
	tag = "account",
	request_body = CodeRequest,
	responses(
		(status = 200, description = "Address confirmed", body = UserProfile),
		(status = 400, description = "Code is invalid or expired"),
		(status = 409, description = "Another account has confirmed the address")
	)
)]
pub async fn verify(
	state: web::Data<AppState>,
	user: AuthUser,
	body: web::Json<CodeRequest>,
) -> ApiResult<HttpResponse> {
	state.auth.confirm_email(user.id, &body.code).await?;
	Ok(HttpResponse::Ok().json(state.auth.profile(user.id).await?))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/account/email/verification")
			.wrap(rate_limit(SEND_SECS_PER_REQUEST, SEND_BURST))
			.route(web::post().to(send_verification))
			.route(web::delete().to(cancel_verification)),
	)
	.service(web::resource("/account/email/verify").route(web::post().to(verify)));
}
