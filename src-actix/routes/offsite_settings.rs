use actix_web::{HttpResponse, web};
use obsidian_backups::{BackupStore, OffsiteCheck, OffsiteConfig, OffsiteState, OffsiteView};
use obsidian_common::CommonError;
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub const OFFSITE_SETTING: &str = "backups.offsite";
const CONFIG_SOURCE: &str = "config";
const PANEL_SOURCE: &str = "panel";

#[derive(Debug, Serialize, ToSchema)]
pub struct OffsiteSettingsView {
	/// `config` when `OBSIDIAN_S3_*` or the config file sets the target, which makes it read-only here; `panel` when it
	/// was set here; absent when off-site backups are off.
	pub source: Option<String>,
	pub target: Option<OffsiteView>,
	pub state: OffsiteState,
}

async fn stored(state: &AppState) -> ApiResult<Option<OffsiteConfig>> {
	Ok(state.auth.secret_setting(OFFSITE_SETTING).await?)
}

async fn view(state: &AppState) -> ApiResult<OffsiteSettingsView> {
	let (source, target) = match &state.config.s3 {
		Some(config) => (Some(CONFIG_SOURCE), Some(config.clone())),
		None => {
			let saved = stored(state).await?;
			(saved.as_ref().map(|_| PANEL_SOURCE), saved)
		}
	};
	let mut current = state.backups.offsite_state();
	if !current.configured
		&& let Some(Err(error)) = target.clone().map(OffsiteConfig::normalized)
	{
		current.error = Some(error.to_string());
	}
	Ok(OffsiteSettingsView { source: source.map(str::to_owned), target: target.map(|config| config.view()), state: current })
}

fn ensure_not_pinned(state: &AppState) -> ApiResult<()> {
	if state.config.s3.is_some() {
		return Err(CommonError::Conflict("OBSIDIAN_S3_* or the config file sets off-site storage, so it cannot be changed here".into()).into());
	}
	Ok(())
}

#[utoipa::path(
	get,
	path = "/api/v1/settings/offsite",
	tag = "settings",
	responses(
		(status = 200, description = "Off-site backup storage, without its secrets", body = OffsiteSettingsView),
		(status = 403, description = "Administrator only")
	)
)]
pub async fn get_offsite(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/settings/offsite",
	tag = "settings",
	request_body(content = OffsiteConfig, description = "Leave `secret_access_key` and `passphrase` empty to keep the stored ones"),
	responses(
		(status = 200, description = "Saved; the bucket is reached on first use", body = OffsiteSettingsView),
		(status = 400, description = "A field is missing or invalid"),
		(status = 409, description = "The environment or config file sets off-site storage")
	)
)]
pub async fn save_offsite(
	state: web::Data<AppState>,
	_admin: AdminUser,
	body: web::Json<OffsiteConfig>,
) -> ApiResult<HttpResponse> {
	ensure_not_pinned(&state)?;
	let config = body.into_inner().keep_secrets_from(stored(&state).await?.as_ref()).normalized()?;
	state.auth.set_secret_setting(OFFSITE_SETTING, &config).await?;
	state.backups.set_offsite(Some(config))?;
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/settings/offsite",
	tag = "settings",
	responses(
		(status = 204, description = "Off-site copies stop. What is already in the bucket stays there"),
		(status = 409, description = "The environment or config file sets off-site storage")
	)
)]
pub async fn remove_offsite(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	ensure_not_pinned(&state)?;
	state.auth.delete_setting(OFFSITE_SETTING).await?;
	state.backups.set_offsite(None)?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/settings/offsite/test",
	tag = "settings",
	request_body(content = Option<OffsiteConfig>, description = "The target to test; empty secrets use the stored ones. Without a body the target in use is tested"),
	responses(
		(status = 200, description = "The bucket accepted a write, a read and a delete, and the passphrase fits", body = OffsiteCheck),
		(status = 400, description = "A field is invalid, or the passphrase does not open the backups already in the bucket"),
		(status = 424, description = "The storage server could not be reached or refused; the message carries its reason")
	)
)]
pub async fn test_offsite(
	state: web::Data<AppState>,
	_admin: AdminUser,
	body: Option<web::Json<OffsiteConfig>>,
) -> ApiResult<HttpResponse> {
	let saved = match &state.config.s3 {
		Some(config) => Some(config.clone()),
		None => stored(&state).await?,
	};
	let candidate = match body.filter(|_| state.config.s3.is_none()) {
		Some(body) => body.into_inner().keep_secrets_from(saved.as_ref()),
		None => saved.ok_or_else(|| CommonError::Invalid("off-site storage is not set up".into()))?,
	};
	match BackupStore::check_offsite(candidate).await {
		Ok(check) => Ok(HttpResponse::Ok().json(check)),
		Err(CommonError::Unavailable(message) | CommonError::Other(message)) => Err(ApiError::Upstream(message)),
		Err(error) => Err(error.into()),
	}
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/settings/offsite")
			.route(web::get().to(get_offsite))
			.route(web::put().to(save_offsite))
			.route(web::delete().to(remove_offsite)),
	)
	.service(web::resource("/settings/offsite/test").route(web::post().to(test_offsite)));
}
