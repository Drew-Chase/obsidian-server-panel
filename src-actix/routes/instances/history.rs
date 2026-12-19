use actix_web::{HttpResponse, get, web};
use chrono::Utc;
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_metrics::LONGEST;
use serde::Deserialize;

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

const DEFAULT_RANGE_SECS: i64 = 60 * 60;

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
	pub from: Option<i64>,
	pub to: Option<i64>,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/stats/history",
	tag = "instances",
	params(
		("id" = i64, Path, description = "Instance id"),
		("from" = Option<i64>, Query, description = "Range start in Unix seconds. Defaults to one hour before `to`"),
		("to" = Option<i64>, Query, description = "Range end in Unix seconds. Defaults to now"),
	),
	responses(
		(status = 200, description = "CPU, memory, players and tick rate over the range. Minutes are kept for 2 days, 10-minute buckets for 14 days and hourly buckets for 90 days", body = obsidian_metrics::History),
		(status = 400, description = "The range is empty or longer than 90 days")
	)
)]
#[get("/instances/{id}/stats/history")]
pub async fn stats_history(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	query: web::Query<HistoryQuery>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONSOLE_READ).await?;
	let to = query.to.unwrap_or_else(|| Utc::now().timestamp());
	let from = query.from.unwrap_or(to.saturating_sub(DEFAULT_RANGE_SECS));
	if from >= to || to.checked_sub(from).is_none_or(|span| span > LONGEST) {
		return Err(CommonError::Invalid(format!("the range must be between 1 second and {} days", LONGEST / 86_400)).into());
	}
	Ok(HttpResponse::Ok().json(state.instances.history(id, from, to).await?))
}
