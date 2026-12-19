use actix_web::{HttpResponse, web};
use obsidian_auth::{OIDC_SETTING, OidcCheck, OidcConfig, OidcView};
use obsidian_common::CommonError;
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::sso::callback_url;
use crate::state::AppState;

const CONFIG_SOURCE: &str = "config";
const PANEL_SOURCE: &str = "panel";

#[derive(Debug, Serialize, ToSchema)]
pub struct SsoSettingsView {
	/// `config` when `OBSIDIAN_OIDC_*` or the config file sets the provider, which makes it read-only here; `panel` when it
	/// was set here; absent when single sign-on is off.
	pub source: Option<String>,
	pub provider: Option<OidcView>,
	/// The redirect URI to register with the provider. Absent until the panel has a public URL.
	pub callback_url: Option<String>,
	/// Why the provider from the environment is not used.
	pub error: Option<String>,
}

async fn view(state: &AppState) -> ApiResult<SsoSettingsView> {
	let (source, provider, error) = match &state.config.oidc {
		Some(pinned) => {
			let error = pinned.clone().normalized().err().map(|error| error.to_string());
			(Some(CONFIG_SOURCE), Some(pinned.view()), error)
		}
		None => {
			let stored: Option<OidcConfig> = state.auth.secret_setting(OIDC_SETTING).await?;
			(stored.as_ref().map(|_| PANEL_SOURCE), stored.map(|config| config.view()), None)
		}
	};
	Ok(SsoSettingsView { source: source.map(str::to_owned), provider, callback_url: callback_url(state), error })
}

fn ensure_not_pinned(state: &AppState) -> ApiResult<()> {
	if state.config.oidc.is_some() {
		return Err(CommonError::Conflict("OBSIDIAN_OIDC_* or the config file sets single sign-on, so it can't be changed here".into()).into());
	}
	Ok(())
}

#[utoipa::path(
	get,
	path = "/api/v1/settings/sso",
	tag = "settings",
	responses(
		(status = 200, description = "The single sign-on provider, without its client secret", body = SsoSettingsView),
		(status = 403, description = "Administrator only")
	)
)]
pub async fn get_sso(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/settings/sso",
	tag = "settings",
	request_body(content = OidcConfig, description = "Leave `client_secret` empty to keep the stored one"),
	responses(
		(status = 200, description = "Saved; the provider is reached at the next sign-in", body = SsoSettingsView),
		(status = 400, description = "A field is missing or invalid"),
		(status = 409, description = "The environment or config file sets single sign-on")
	)
)]
pub async fn save_sso(state: web::Data<AppState>, _admin: AdminUser, body: web::Json<OidcConfig>) -> ApiResult<HttpResponse> {
	ensure_not_pinned(&state)?;
	state.auth.save_oidc(body.into_inner()).await?;
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/settings/sso",
	tag = "settings",
	responses(
		(status = 204, description = "Single sign-on is off. Connected accounts stay connected in case it is set up again"),
		(status = 409, description = "The environment or config file sets single sign-on")
	)
)]
pub async fn remove_sso(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	ensure_not_pinned(&state)?;
	state.auth.remove_oidc().await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/settings/sso/test",
	tag = "settings",
	request_body(content = Option<OidcConfig>, description = "The provider to test. Without a body the provider in use is tested"),
	responses(
		(status = 200, description = "The provider's discovery document was read", body = OidcCheck),
		(status = 400, description = "A field is invalid"),
		(status = 424, description = "The provider could not be reached or its discovery document is not valid")
	)
)]
pub async fn test_sso(
	state: web::Data<AppState>,
	_admin: AdminUser,
	body: Option<web::Json<OidcConfig>>,
) -> ApiResult<HttpResponse> {
	match state.auth.check_oidc(body.map(web::Json::into_inner)).await {
		Ok(check) => Ok(HttpResponse::Ok().json(check)),
		Err(CommonError::Unavailable(message)) => Err(ApiError::Upstream(message)),
		Err(error) => Err(error.into()),
	}
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/settings/sso")
			.route(web::get().to(get_sso))
			.route(web::put().to(save_sso))
			.route(web::delete().to(remove_sso)),
	)
	.service(web::resource("/settings/sso/test").route(web::post().to(test_sso)));
}
