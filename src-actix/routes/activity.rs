use std::time::Duration;

use actix_web::{HttpResponse, get, web};
use obsidian_activity::{Action, ActivityActor, ActivityFilter, ActivityPage, Actor, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::{InstanceId, TaskStatus};

use crate::auth::{AdminUser, AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

const CREATION_POLL: Duration = Duration::from_secs(2);

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/activity",
	tag = "activity",
	params(ActivityFilter),
	responses((status = 200, description = "Newest entries first", body = ActivityPage), (status = 403, description = "Missing activity.read"))
)]
#[get("/instances/{id}/activity")]
pub async fn instance_activity(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	query: web::Query<ActivityFilter>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::ACTIVITY_READ).await?;
	let filter = ActivityFilter { instance_id: Some(id), ..query.into_inner() };
	let page = state.activity.list(&filter).await?;
	Ok(HttpResponse::Ok().json(hide_others_ips(&user, page)))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/activity/users",
	tag = "activity",
	responses((status = 200, description = "Accounts with entries for this server", body = [ActivityActor]))
)]
#[get("/instances/{id}/activity/users")]
pub async fn instance_activity_users(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::ACTIVITY_READ).await?;
	Ok(HttpResponse::Ok().json(state.activity.actors(Some(id)).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/activity",
	tag = "activity",
	params(ActivityFilter),
	responses((status = 200, description = "Every server's entries, newest first", body = ActivityPage), (status = 403, description = "Administrator only"))
)]
#[get("/activity")]
pub async fn panel_activity(
	state: web::Data<AppState>,
	_admin: AdminUser,
	query: web::Query<ActivityFilter>,
) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.activity.list(&query).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/activity/users",
	tag = "activity",
	responses((status = 200, description = "Accounts with entries on any server", body = [ActivityActor]), (status = 403, description = "Administrator only"))
)]
#[get("/activity/users")]
pub async fn panel_activity_users(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.activity.actors(None).await?))
}

/// Members see where their own actions came from, but only administrators see other people's addresses.
fn hide_others_ips(viewer: &obsidian_auth::AuthUser, mut page: ActivityPage) -> ActivityPage {
	if !viewer.is_admin {
		for entry in page.entries.iter_mut().filter(|entry| entry.user_id != Some(viewer.id)) {
			entry.ip = None;
		}
	}
	page
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(instance_activity_users)
		.service(instance_activity)
		.service(panel_activity_users)
		.service(panel_activity);
}

/// Servers made by a background task get their id only when the task finishes, so the entry waits for it.
pub fn record_created_by_task(state: &AppState, task_id: u64, actor: Actor, details: String) {
	let (tasks, activity) = (state.tasks.clone(), state.activity.clone());
	tokio::spawn(async move {
		let mut poll = tokio::time::interval(CREATION_POLL);
		loop {
			poll.tick().await;
			let Some(task) = tasks.get(task_id) else { return };
			match task.status {
				TaskStatus::Running => continue,
				TaskStatus::Failed => return,
				TaskStatus::Finished => {
					let created = task.result.as_ref().and_then(|result| result["instance_id"].as_i64());
					if let Some(instance) = created {
						activity.record(NewActivity::new(instance, actor, Action::InstanceCreate).details(details));
					}
					return;
				}
			}
		}
	});
}
