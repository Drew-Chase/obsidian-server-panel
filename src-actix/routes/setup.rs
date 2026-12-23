use actix_web::{HttpRequest, HttpResponse, web};
use obsidian_auth::{NewUser, UserProfile};
use obsidian_common::CommonError;
use serde::Deserialize;
use utoipa::ToSchema;

use crate::config::SmtpConfig;
use crate::email::SMTP_SETTING;
use crate::error::ApiResult;
use crate::routes::auth::rate_limit;
use crate::routes::auth::support::{client, normalize_public_url, request_origin, session_cookie};
use crate::routes::settings::{TIMEZONE_KEY, store_runtime_defaults, validate_stop_timeout, validate_timezone};
use crate::setup_code;
use crate::state::AppState;

const SETUP_SECS_PER_REQUEST: u64 = 6;
const SETUP_BURST: u32 = 10;

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupRequest {
	/// Printed in the panel's log and by `obsidian setup-code`.
	pub setup_code: String,
	pub username: String,
	pub email: Option<String>,
	pub password: String,
	pub timezone: Option<String>,
	pub upnp_default: Option<bool>,
	/// Between 5 and 600 seconds.
	pub stop_timeout_secs: Option<u64>,
	/// Defaults to the origin the wizard was opened from.
	pub public_url: Option<String>,
	#[schema(value_type = Option<Object>)]
	pub smtp: Option<SmtpConfig>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupCodeRequest {
	pub setup_code: String,
}

async fn verify_code(state: &AppState, code: &str) -> ApiResult<()> {
	if !state.auth.setup_required().await? {
		return Err(CommonError::Conflict("setup has already been completed".into()).into());
	}
	Ok(setup_code::verify(state.paths.data_dir(), state.config.setup_code.as_deref(), code)?)
}

#[utoipa::path(
	post,
	path = "/api/v1/setup/code",
	tag = "setup",
	request_body = SetupCodeRequest,
	responses(
		(status = 204, description = "The setup code is correct"),
		(status = 403, description = "Setup code is not correct"),
		(status = 409, description = "Setup has already been completed"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn check_setup_code(state: web::Data<AppState>, body: web::Json<SetupCodeRequest>) -> ApiResult<HttpResponse> {
	verify_code(&state, &body.setup_code).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/setup",
	tag = "setup",
	request_body = SetupRequest,
	responses(
		(status = 201, description = "Administrator created and signed in", body = UserProfile),
		(status = 400, description = "Invalid details"),
		(status = 403, description = "Setup code is not correct"),
		(status = 409, description = "Setup has already been completed"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn complete_setup(
	state: web::Data<AppState>,
	req: HttpRequest,
	body: web::Json<SetupRequest>,
) -> ApiResult<HttpResponse> {
	let body = body.into_inner();
	verify_code(&state, &body.setup_code).await?;
	if body.upnp_default == Some(true) {
		state.instances.refuse_when_hosted("UPnP")?;
	}
	let tz = body.timezone.as_deref().map(validate_timezone).transpose()?;
	let stop_timeout_secs = body.stop_timeout_secs.map(validate_stop_timeout).transpose()?;
	let public_url = match (&state.config.public_url, &body.public_url) {
		(Some(_), _) => None,
		(None, Some(url)) => Some(normalize_public_url(url)?),
		(None, None) => normalize_public_url(&request_origin(&req)).ok(),
	};
	let user = state
		.auth
		.create_first_admin(&NewUser {
			username: body.username,
			email: body.email.filter(|email| !email.is_empty()),
			password: body.password,
			is_admin: true,
			instance_limit: None,
		})
		.await?;
	setup_code::discard(state.paths.data_dir());
	if let (Some(timezone), Some(tz)) = (&body.timezone, tz) {
		state.auth.set_setting(TIMEZONE_KEY, timezone).await?;
		state.scheduler.set_tz(tz).await?;
		state.instances.set_timezone(tz.name());
	}
	store_runtime_defaults(&state, body.upnp_default, stop_timeout_secs).await?;
	if let Some(url) = public_url {
		state.public_url.save(&state.auth, Some(url)).await?;
	}
	if let Some(smtp) = &body.smtp {
		state.auth.set_secret_setting(SMTP_SETTING, smtp).await?;
	}
	let client = client(&req);
	state.auth.trust_ip(user.id, &client).await?;
	let token = state.auth.start_session(user.id, &client).await?;
	Ok(HttpResponse::Created()
		.cookie(session_cookie(&state, &req, token))
		.json(user))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::scope("/setup")
			.wrap(rate_limit(SETUP_SECS_PER_REQUEST, SETUP_BURST))
			.route("", web::post().to(complete_setup))
			.route("/code", web::post().to(check_setup_code)),
	);
}
