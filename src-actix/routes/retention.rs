use obsidian_common::CommonError;
use obsidian_db::{MAX_RETENTION_DAYS, MIN_RETENTION_DAYS, NOTIFICATIONS_KEY, Retention, SCHEDULE_RUNS_KEY, SECURITY_EVENTS_KEY};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::config::Config;
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct RetentionView {
	/// Days sign-in and account security events are kept.
	pub security_events_days: u32,
	/// `env` when `OBSIDIAN_SECURITY_RETENTION_DAYS` or the config file pins it read-only, `panel` when stored in the panel.
	pub security_events_source: Option<String>,
	/// Days read notifications are kept. Unread ones are kept for at least a year.
	pub notifications_days: u32,
	/// `env` when `OBSIDIAN_NOTIFICATION_RETENTION_DAYS` or the config file pins it read-only, `panel` when stored in the panel.
	pub notifications_source: Option<String>,
	/// Days a schedule's run history is kept. Its 20 newest runs always stay.
	pub schedule_runs_days: u32,
	/// `env` when `OBSIDIAN_SCHEDULE_RUN_RETENTION_DAYS` or the config file pins it read-only, `panel` when stored in the panel.
	pub schedule_runs_source: Option<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct RetentionUpdate {
	/// Between 1 and 3650 days. Ignored when the environment sets it.
	pub security_events_days: Option<u32>,
	/// Between 1 and 3650 days. Ignored when the environment sets it.
	pub notifications_days: Option<u32>,
	/// Between 1 and 3650 days. Ignored when the environment sets it.
	pub schedule_runs_days: Option<u32>,
}

fn pinned(config: &Config) -> [(&'static str, Option<u32>); 3] {
	[
		(SECURITY_EVENTS_KEY, config.security_retention_days),
		(NOTIFICATIONS_KEY, config.notification_retention_days),
		(SCHEDULE_RUNS_KEY, config.schedule_run_retention_days),
	]
}

fn validate(days: u32, what: &str) -> ApiResult<u32> {
	if (MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&days) {
		Ok(days)
	} else {
		Err(CommonError::Invalid(format!("{what} must be kept between {MIN_RETENTION_DAYS} and {MAX_RETENTION_DAYS} days")).into())
	}
}

fn requested(update: &RetentionUpdate) -> [(&'static str, &'static str, Option<u32>); 3] {
	[
		(SECURITY_EVENTS_KEY, "security events", update.security_events_days),
		(NOTIFICATIONS_KEY, "notifications", update.notifications_days),
		(SCHEDULE_RUNS_KEY, "schedule runs", update.schedule_runs_days),
	]
}

pub fn validate_update(update: &RetentionUpdate) -> ApiResult<()> {
	for (_, what, days) in requested(update) {
		days.map(|days| validate(days, what)).transpose()?;
	}
	Ok(())
}

pub async fn store(state: &AppState, update: &RetentionUpdate) -> ApiResult<()> {
	validate_update(update)?;
	for ((key, _, days), (_, env)) in requested(update).into_iter().zip(pinned(&state.config)) {
		if let Some(days) = days.filter(|_| env.is_none()) {
			state.auth.set_setting(key, &days.to_string()).await?;
		}
	}
	Ok(())
}

const LABELS: [&str; 3] = ["security events", "notifications", "schedule runs"];

/// An environment value is authoritative on every boot, so it cannot silently go stale.
pub async fn seed(state: &AppState) -> ApiResult<()> {
	for ((key, env), what) in pinned(&state.config).into_iter().zip(LABELS) {
		if let Some(days) = env {
			state.auth.set_setting(key, &validate(days, what)?.to_string()).await?;
		}
	}
	Ok(())
}

async fn source(state: &AppState, (key, env): (&str, Option<u32>)) -> ApiResult<Option<String>> {
	let stored = state.auth.setting(key).await?.is_some();
	Ok(match (env.is_some(), stored) {
		(true, _) => Some("env".to_owned()),
		(false, true) => Some("panel".to_owned()),
		(false, false) => None,
	})
}

pub async fn view(state: &AppState) -> ApiResult<RetentionView> {
	let retention = Retention::load(state.db.pool()).await?;
	let [security, notifications, runs] = pinned(&state.config);
	Ok(RetentionView {
		security_events_days: retention.security_events_days,
		security_events_source: source(state, security).await?,
		notifications_days: retention.notifications_days,
		notifications_source: source(state, notifications).await?,
		schedule_runs_days: retention.schedule_runs_days,
		schedule_runs_source: source(state, runs).await?,
	})
}
