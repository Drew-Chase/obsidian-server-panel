use actix_web::{HttpResponse, get, web};
use obsidian_auth::Permission;
use obsidian_common::CommonError;
use obsidian_metrics::{CONTENT_TYPE, ServerReading, exposition};
use obsidian_runner::RunState;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;

pub const METRICS_ENABLED_KEY: &str = "metrics_enabled";
const MIB: u64 = 1024 * 1024;

pub async fn enabled(state: &AppState) -> ApiResult<bool> {
	if let Some(enabled) = state.config.metrics_enabled {
		return Ok(enabled);
	}
	Ok(state.auth.setting(METRICS_ENABLED_KEY).await?.as_deref() == Some("true"))
}

#[utoipa::path(
	get,
	path = "/api/v1/metrics",
	tag = "metrics",
	responses(
		(status = 200, description = "Every server the caller can read the console of, in the OpenMetrics text format. Scrape it with an API token as the bearer credential", content_type = "application/openmetrics-text", body = String),
		(status = 401, description = "No session or API token"),
		(status = 404, description = "The metrics endpoint is turned off in Settings")
	)
)]
#[get("/metrics")]
pub async fn metrics(state: web::Data<AppState>, user: AuthUser) -> ApiResult<HttpResponse> {
	if !enabled(&state).await? {
		return Err(CommonError::NotFound("the metrics endpoint is turned off".into()).into());
	}
	let mut readings = Vec::new();
	for instance in state.instances.list_for(user.id).await? {
		if !state.auth.instance_permission(&user, instance.id).await?.contains(Permission::CONSOLE_READ) {
			continue;
		}
		let status = state.instances.status(instance.id).await?;
		let stats = state.instances.stats(instance.id).await?;
		readings.push(ServerReading {
			id: instance.id,
			name: instance.name,
			running: status.state == RunState::Running,
			cpu_percent: stats.cpu_percent,
			memory_bytes: stats.memory_bytes,
			memory_limit_bytes: u64::from(instance.memory_max_mb) * MIB,
			players_online: stats.players_online,
			players_max: stats.max_players,
			tps: stats.ticks.tps,
			mspt: stats.ticks.mspt,
		});
	}
	Ok(HttpResponse::Ok().content_type(CONTENT_TYPE).body(exposition(&readings)?))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(metrics);
}
