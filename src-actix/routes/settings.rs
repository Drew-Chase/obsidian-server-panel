use obsidian_instances::settings::{DEFAULT_STOP_TIMEOUT_SECS, STOP_TIMEOUT_KEY, UPNP_DEFAULT_KEY};
use actix_web::{HttpResponse, web};
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

use obsidian_activity::{MAX_RETENTION_DAYS, MIN_RETENTION_DAYS, RETENTION_KEY};
use obsidian_auth::TwoFactorPolicy;
use obsidian_backups::BackupStore;
use chrono_tz::Tz;
use obsidian_common::CommonError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::AdminUser;
use crate::config::{SmtpConfig, SmtpTls};
use crate::email::{self, SMTP_SETTING};
use crate::error::ApiResult;
use crate::routes::auth::support::normalize_public_url;
use crate::routes::java::TaskStarted;
use crate::routes::retention::{self, RetentionUpdate, RetentionView};
use crate::shutdown;
use crate::routes::metrics::{self, METRICS_ENABLED_KEY};
use crate::state::AppState;
use crate::updates::{self, UPDATE_CHECK_KEY};

pub const TIMEZONE_KEY: &str = "timezone";
pub const DISK_WARN_KEY: &str = "disk_warn_gb";
pub const DEFAULT_DISK_WARN_GB: u64 = 5;
const DISK_WARN_RANGE: RangeInclusive<u64> = 0..=100_000;
const STOP_TIMEOUT_RANGE: RangeInclusive<u64> = 5..=600;
const ENV_SOURCE: &str = "env";
const PANEL_SOURCE: &str = "panel";
/// Set by the hosting provider on a hosted panel, so read-only.
const HOSTING_SOURCE: &str = "hosting";

#[derive(Debug, Serialize, ToSchema)]
pub struct SmtpView {
	pub host: String,
	pub port: u16,
	pub username: Option<String>,
	pub from: String,
	pub tls: String,
	pub password_set: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SettingsView {
	pub timezone: String,
	pub upnp_default: bool,
	/// `env` when `OBSIDIAN_UPNP_DEFAULT` or the config file pins it read-only, `panel` when stored in the panel.
	pub upnp_default_source: Option<String>,
	/// Seconds a stopping server gets to save before it is killed.
	pub stop_timeout_secs: u64,
	/// `env` when `OBSIDIAN_STOP_TIMEOUT_SECS` or the config file pins it read-only, `panel` when stored in the panel.
	pub stop_timeout_source: Option<String>,
	/// Seconds the host (Docker) gives the panel to stop, when known.
	pub stop_grace_secs: Option<u64>,
	/// Longest stop timeout that still fits in the grace period, when the grace period is known.
	pub max_stop_timeout_secs: Option<u64>,
	/// The stop timeout is longer than the grace period allows, so a server can be killed while it saves.
	pub stop_timeout_exceeds_grace: bool,
	/// Administrators are warned when a disk has less than this many gigabytes free. `0` turns the warning off.
	pub disk_warn_gb: u64,
	/// `env` when `OBSIDIAN_DISK_WARN_GB` or the config file pins it read-only, `panel` when stored in the panel.
	pub disk_warn_source: Option<String>,
	pub public_url: Option<String>,
	/// `config` when the public URL comes from the environment or config file and is read-only here.
	pub public_url_source: Option<String>,
	pub smtp: Option<SmtpView>,
	/// Folder that holds every server's backups.
	pub backups_dir: String,
	/// Folder used when none is chosen.
	pub default_backups_dir: String,
	/// `env` when `OBSIDIAN_BACKUPS_DIR` or the config file pins it read-only, `panel` when chosen in the panel.
	pub backups_dir_source: Option<String>,
	/// Days each server's activity entries are kept.
	pub activity_retention_days: u32,
	/// `env` when `OBSIDIAN_ACTIVITY_RETENTION_DAYS` or the config file pins it read-only, `panel` when stored in the panel.
	pub activity_retention_source: Option<String>,
	pub retention: RetentionView,
	/// `config` when SMTP comes from the environment or config file and is read-only here, `panel` otherwise.
	pub smtp_source: Option<String>,
	/// Who must use an authenticator app, and whether it is asked for at every sign-in.
	pub two_factor_policy: TwoFactorPolicy,
	/// `env` when `OBSIDIAN_TWO_FACTOR` or the config file pins it read-only, `panel` when stored in the panel.
	pub two_factor_policy_source: Option<String>,
	/// Whether `/api/v1/metrics` answers Prometheus scrapes.
	pub metrics_enabled: bool,
	/// `env` when `OBSIDIAN_METRICS_ENABLED` or the config file pins it read-only, `panel` when stored in the panel.
	pub metrics_enabled_source: Option<String>,
	/// Whether the panel asks GitHub for new releases.
	pub update_check: bool,
	/// `env` when `OBSIDIAN_UPDATE_CHECK` or the config file pins it read-only, `panel` when stored in the panel.
	pub update_check_source: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SettingsUpdate {
	pub timezone: Option<String>,
	pub upnp_default: Option<bool>,
	/// Between 5 and 600 seconds. Ignored when the environment sets it.
	pub stop_timeout_secs: Option<u64>,
	/// Gigabytes of free disk space below which administrators are warned, up to 100000. `0` turns the warning off. Ignored when the environment sets it.
	pub disk_warn_gb: Option<u64>,
	/// Empty string clears the panel-managed value.
	pub public_url: Option<String>,
	/// Omitting `password` keeps the stored one.
	#[schema(value_type = Option<Object>)]
	pub smtp: Option<SmtpConfig>,
	/// Between 1 and 3650 days. Ignored when the environment sets it.
	pub activity_retention_days: Option<u32>,
	/// How long security events, notifications and schedule runs are kept.
	pub retention: Option<RetentionUpdate>,
	/// Requiring two-factor needs it on your own account first. Ignored when the environment sets it.
	pub two_factor_policy: Option<TwoFactorPolicy>,
	/// Turns the Prometheus endpoint on or off. Ignored when the environment sets it.
	pub metrics_enabled: Option<bool>,
	/// Turns the check for new releases on or off. Ignored when the environment sets it.
	pub update_check: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BackupLocationUpdate {
	/// Absolute folder for every server's backups. Empty or omitted goes back to the default folder.
	pub path: Option<String>,
	/// Move the existing backups to the new folder. Otherwise they stay behind and drop out of the panel.
	pub move_existing: bool,
}

pub fn validate_timezone(value: &str) -> ApiResult<Tz> {
	value
		.parse::<Tz>()
		.map_err(|_| CommonError::Invalid(format!("unknown timezone {value}")).into())
}

pub fn validate_stop_timeout(secs: u64) -> ApiResult<u64> {
	if STOP_TIMEOUT_RANGE.contains(&secs) {
		Ok(secs)
	} else {
		Err(CommonError::Invalid(format!(
			"stop timeout must be between {} and {} seconds",
			STOP_TIMEOUT_RANGE.start(),
			STOP_TIMEOUT_RANGE.end()
		))
		.into())
	}
}

fn validate_retention(days: u32) -> ApiResult<u32> {
	if (MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&days) {
		Ok(days)
	} else {
		Err(CommonError::Invalid(format!(
			"activity must be kept between {MIN_RETENTION_DAYS} and {MAX_RETENTION_DAYS} days"
		))
		.into())
	}
}

pub fn validate_disk_warn(gb: u64) -> ApiResult<u64> {
	if DISK_WARN_RANGE.contains(&gb) {
		Ok(gb)
	} else {
		Err(CommonError::Invalid(format!("the disk warning must be between {} and {} GB", DISK_WARN_RANGE.start(), DISK_WARN_RANGE.end())).into())
	}
}

pub async fn disk_warn_gb(state: &AppState) -> ApiResult<u64> {
	if let Some(gb) = state.config.disk_warn_gb {
		return Ok(gb);
	}
	let stored = state.auth.setting(DISK_WARN_KEY).await?;
	Ok(stored.and_then(|value| value.trim().parse().ok()).unwrap_or(DEFAULT_DISK_WARN_GB))
}

fn source(from_env: bool, stored: bool) -> Option<String> {
	let label = match (from_env, stored) {
		(true, _) => ENV_SOURCE,
		(false, true) => PANEL_SOURCE,
		(false, false) => return None,
	};
	Some(label.to_owned())
}

/// Copies environment-supplied defaults into the settings table, which the instance manager reads directly.
/// Runs on every boot so an env value is authoritative and cannot silently go stale.
pub async fn seed_from_config(state: &AppState) -> ApiResult<()> {
	if let Some(upnp) = state.config.upnp_default {
		state.auth.set_setting(UPNP_DEFAULT_KEY, bool_value(upnp)).await?;
	}
	if let Some(secs) = state.config.stop_timeout_secs {
		state
			.auth
			.set_setting(STOP_TIMEOUT_KEY, &validate_stop_timeout(secs)?.to_string())
			.await?;
	}
	if let Some(days) = state.config.activity_retention_days {
		state.auth.set_setting(RETENTION_KEY, &validate_retention(days)?.to_string()).await?;
	}
	retention::seed(state).await?;
	if let Some(policy) = state.config.two_factor {
		state.auth.set_two_factor_policy(None, policy).await?;
	}
	if let Some(enabled) = state.config.metrics_enabled {
		state.auth.set_setting(METRICS_ENABLED_KEY, bool_value(enabled)).await?;
	}
	Ok(())
}

/// Persists panel-managed runtime defaults. Values pinned by the environment are skipped and stay read-only.
/// `stop_timeout_secs` must already be validated with [`validate_stop_timeout`].
pub async fn store_runtime_defaults(
	state: &AppState,
	upnp_default: Option<bool>,
	stop_timeout_secs: Option<u64>,
) -> ApiResult<()> {
	if let Some(upnp) = upnp_default.filter(|_| state.config.upnp_default.is_none()) {
		state.auth.set_setting(UPNP_DEFAULT_KEY, bool_value(upnp)).await?;
	}
	if let Some(secs) = stop_timeout_secs.filter(|_| state.config.stop_timeout_secs.is_none()) {
		state.auth.set_setting(STOP_TIMEOUT_KEY, &secs.to_string()).await?;
	}
	Ok(())
}

fn bool_value(value: bool) -> &'static str {
	if value { "true" } else { "false" }
}

/// The stop timeout in force: the environment value, else the stored setting, else the default.
pub async fn effective_stop_timeout_secs(state: &AppState) -> ApiResult<u64> {
	if let Some(secs) = state.config.stop_timeout_secs {
		return Ok(secs);
	}
	let stored = state.auth.setting(STOP_TIMEOUT_KEY).await?;
	Ok(stored.and_then(|value| value.trim().parse().ok()).unwrap_or(DEFAULT_STOP_TIMEOUT_SECS))
}

async fn view(state: &AppState) -> ApiResult<SettingsView> {
	let stored: Option<SmtpConfig> = state.auth.secret_setting(SMTP_SETTING).await?;
	let (smtp, smtp_source) = match (&state.config.smtp, stored) {
		(Some(config), _) => (Some(config.clone()), Some("config")),
		(None, Some(stored)) => (Some(stored), Some("panel")),
		(None, None) => (None, None),
	};
	let timezone = state
		.auth
		.setting(TIMEZONE_KEY)
		.await?
		.unwrap_or_else(|| state.config.timezone.clone());
	let stored_upnp = state.auth.setting(UPNP_DEFAULT_KEY).await?;
	let upnp_default = state
		.config
		.upnp_default
		.unwrap_or_else(|| stored_upnp.as_deref() == Some("true"));
	let upnp_default_source = source(state.config.upnp_default.is_some(), stored_upnp.is_some());
	let hosted = state.instances.is_hosted();
	let hosting_source = || Some(HOSTING_SOURCE.to_owned());
	let (upnp_default, upnp_default_source) = if hosted { (false, hosting_source()) } else { (upnp_default, upnp_default_source) };
	let stop_timeout_source = source(
		state.config.stop_timeout_secs.is_some(),
		state.auth.setting(STOP_TIMEOUT_KEY).await?.is_some(),
	);
	let stop_timeout_secs = effective_stop_timeout_secs(state).await?;
	let disk_warn_source = source(state.config.disk_warn_gb.is_some(), state.auth.setting(DISK_WARN_KEY).await?.is_some());
	let backups_dir_source = source(
		state.config.backups_dir.is_some(),
		BackupStore::saved_location(&state.db).await?.is_some(),
	);
	let stored_retention = state.auth.setting(RETENTION_KEY).await?;
	let activity_retention_source = source(state.config.activity_retention_days.is_some(), stored_retention.is_some());
	let activity_retention_days = state.activity.retention_days().await?;
	let stored_policy = state.auth.setting(obsidian_auth::TWO_FACTOR_POLICY_KEY).await?;
	let two_factor_policy_source = source(state.config.two_factor.is_some(), stored_policy.is_some());
	let two_factor_policy = state.auth.two_factor_policy().await?;
	let metrics_enabled_source = source(
		state.config.metrics_enabled.is_some(),
		state.auth.setting(METRICS_ENABLED_KEY).await?.is_some(),
	);
	let update_check_source = source(state.config.update_check.is_some(), state.auth.setting(UPDATE_CHECK_KEY).await?.is_some());
	let public_url = state.public_url.get();
	let public_url_source = match (&state.config.public_url, &public_url) {
		_ if hosted => hosting_source(),
		(Some(_), _) => Some("config".to_owned()),
		(None, Some(_)) => Some(PANEL_SOURCE.to_owned()),
		(None, None) => None,
	};
	Ok(SettingsView {
		timezone,
		upnp_default,
		upnp_default_source,
		stop_timeout_secs,
		stop_timeout_source,
		stop_grace_secs: shutdown::grace_secs(&state.config),
		max_stop_timeout_secs: shutdown::max_stop_timeout_secs(&state.config),
		stop_timeout_exceeds_grace: shutdown::exceeds_grace(&state.config, stop_timeout_secs),
		disk_warn_gb: disk_warn_gb(state).await?,
		disk_warn_source,
		public_url,
		public_url_source,
		smtp: smtp.map(smtp_view),
		smtp_source: smtp_source.map(str::to_owned),
		backups_dir: state.backups.location().display().to_string(),
		default_backups_dir: state.paths.backups_dir.display().to_string(),
		backups_dir_source: if hosted { hosting_source() } else { backups_dir_source },
		activity_retention_days,
		activity_retention_source,
		retention: retention::view(state).await?,
		two_factor_policy,
		two_factor_policy_source,
		metrics_enabled: metrics::enabled(state).await?,
		metrics_enabled_source,
		update_check: updates::check_enabled(state).await?,
		update_check_source,
	})
}

fn smtp_view(smtp: SmtpConfig) -> SmtpView {
	let tls = match smtp.tls {
		SmtpTls::None => "none",
		SmtpTls::Starttls => "starttls",
		SmtpTls::Tls => "tls",
	};
	SmtpView {
		host: smtp.host,
		port: smtp.port,
		username: smtp.username,
		from: smtp.from,
		tls: tls.to_owned(),
		password_set: smtp.password.is_some(),
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/settings",
	tag = "settings",
	responses((status = 200, description = "Panel settings", body = SettingsView), (status = 403, description = "Administrator only"))
)]
pub async fn get_settings(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/settings",
	tag = "settings",
	request_body = SettingsUpdate,
	responses((status = 200, description = "Updated settings", body = SettingsView), (status = 400, description = "Invalid value"))
)]
pub async fn update_settings(
	state: web::Data<AppState>,
	admin: AdminUser,
	body: web::Json<SettingsUpdate>,
) -> ApiResult<HttpResponse> {
	let body = body.into_inner();
	if body.public_url.is_some() {
		state.instances.refuse_when_hosted("the public URL")?;
	}
	if body.upnp_default == Some(true) {
		state.instances.refuse_when_hosted("UPnP")?;
	}
	if let Some(policy) = body.two_factor_policy.filter(|_| state.config.two_factor.is_none()) {
		state.auth.set_two_factor_policy(Some(admin.id), policy).await?;
		crate::ws::access_changed_for_everyone(&state.bus);
	}
	if let Some(timezone) = &body.timezone {
		let tz = validate_timezone(timezone)?;
		state.auth.set_setting(TIMEZONE_KEY, timezone).await?;
		state.scheduler.set_tz(tz).await?;
		state.instances.set_timezone(tz.name());
	}
	let stop_timeout_secs = body.stop_timeout_secs.map(validate_stop_timeout).transpose()?;
	if let Some(retention) = &body.retention {
		retention::validate_update(retention)?;
	}
	let retention_days = body.activity_retention_days.map(validate_retention).transpose()?;
	if let Some(gb) = body.disk_warn_gb.map(validate_disk_warn).transpose()?.filter(|_| state.config.disk_warn_gb.is_none()) {
		state.auth.set_setting(DISK_WARN_KEY, &gb.to_string()).await?;
	}
	store_runtime_defaults(&state, body.upnp_default, stop_timeout_secs).await?;
	if let Some(days) = retention_days.filter(|_| state.config.activity_retention_days.is_none()) {
		state.auth.set_setting(RETENTION_KEY, &days.to_string()).await?;
	}
	if let Some(retention) = &body.retention {
		retention::store(&state, retention).await?;
	}
	if stop_timeout_secs.is_some() {
		shutdown::warn_if_exceeds_grace(&state.config, effective_stop_timeout_secs(&state).await?);
	}
	if let Some(enabled) = body.metrics_enabled.filter(|_| state.config.metrics_enabled.is_none()) {
		state.auth.set_setting(METRICS_ENABLED_KEY, bool_value(enabled)).await?;
	}
	if let Some(enabled) = body.update_check.filter(|_| state.config.update_check.is_none()) {
		state.auth.set_setting(UPDATE_CHECK_KEY, bool_value(enabled)).await?;
	}
	match body.public_url.as_deref().map(str::trim) {
		Some("") => state.public_url.save(&state.auth, None).await?,
		Some(url) => {
			state.public_url.save(&state.auth, Some(normalize_public_url(url)?)).await?
		}
		None => {}
	}
	if body.smtp.is_some() && state.config.smtp.is_some() {
		state.instances.refuse_when_hosted("the mail settings")?;
	}
	if let Some(mut smtp) = body.smtp {
		if smtp.password.is_none() {
			let stored: Option<SmtpConfig> = state.auth.secret_setting(SMTP_SETTING).await?;
			smtp.password = stored.and_then(|stored| stored.password);
		}
		state.auth.set_secret_setting(SMTP_SETTING, &smtp).await?;
	}
	Ok(HttpResponse::Ok().json(view(&state).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/settings/smtp",
	tag = "settings",
	responses((status = 204, description = "Panel-managed SMTP removed"))
)]
pub async fn remove_smtp(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	state.auth.delete_setting(SMTP_SETTING).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/settings/smtp/test",
	tag = "settings",
	responses(
		(status = 204, description = "Test email sent to the administrator's address"),
		(status = 400, description = "SMTP is not configured or the account has no email address"),
		(status = 424, description = "The mail server could not be reached or refused the message; the message carries the server's reason")
	)
)]
pub async fn test_smtp(state: web::Data<AppState>, admin: AdminUser) -> ApiResult<HttpResponse> {
	let profile = state.auth.profile(admin.id).await?;
	let to = profile
		.email
		.ok_or_else(|| CommonError::Invalid("add an email address to your account first".into()))?;
	email::send_test(&state, &to).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/settings/backups-dir",
	tag = "settings",
	request_body = BackupLocationUpdate,
	responses(
		(status = 202, description = "The backup folder is changing as a background task", body = TaskStarted),
		(status = 400, description = "The folder cannot be used"),
		(status = 409, description = "The environment pins the folder, or it is already changing")
	)
)]
pub async fn change_backups_dir(
	state: web::Data<AppState>,
	admin: AdminUser,
	body: web::Json<BackupLocationUpdate>,
) -> ApiResult<HttpResponse> {
	state.instances.refuse_when_hosted("the backup folder")?;
	if state.config.backups_dir.is_some() {
		return Err(CommonError::Conflict("OBSIDIAN_BACKUPS_DIR sets the backup folder, so it cannot be changed here".into()).into());
	}
	let BackupLocationUpdate { path, move_existing } = body.into_inner();
	let chosen = path.as_deref().map(str::trim).filter(|path| !path.is_empty()).map(PathBuf::from);
	let remember = chosen.is_some();
	let target = chosen.unwrap_or_else(|| state.paths.backups_dir.clone());
	let target = state.backups.check_location(target, move_existing).await?;
	let title = if move_existing { "Move backups" } else { "Change the backup folder" };
	let task = state.tasks.create("backups_relocate", format!("{title} to {}", target.display()), Some(admin.id));
	let started = TaskStarted { task_id: task.id() };
	let backups = Arc::clone(&state.backups);
	tokio::spawn(async move {
		task.allow_cancel(move_existing);
		let outcome = backups.relocate(target.clone(), move_existing, remember, &task).await;
		match outcome {
			Ok(()) => task.finish(serde_json::json!({ "path": target })),
			Err(error) => task.fail(error),
		}
	});
	Ok(HttpResponse::Accepted().json(started))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::resource("/settings")
			.route(web::get().to(get_settings))
			.route(web::put().to(update_settings)),
	)
	.service(web::resource("/settings/smtp").route(web::delete().to(remove_smtp)))
	.service(web::resource("/settings/smtp/test").route(web::post().to(test_smtp)))
	.service(web::resource("/settings/backups-dir").route(web::post().to(change_backups_dir)));
}
