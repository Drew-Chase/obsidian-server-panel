use actix_web::{HttpResponse, delete, put, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_common::{InstanceId, UserId};
use obsidian_instances::Suspension;

use super::{AccountView, SuspendRequest, account_view, announce_access};
use crate::auth::Provisioner;
use crate::error::ApiResult;
use crate::state::AppState;

#[utoipa::path(
	put,
	path = "/api/v1/users/{id}/suspension",
	tag = "provisioning",
	params(("id" = i64, Path, description = "User id")),
	request_body = SuspendRequest,
	responses(
		(status = 200, description = "Suspended; the account's servers stop in the background. Repeating the call only updates the reason.", body = AccountView),
		(status = 404, description = "Unknown user"),
		(status = 409, description = "Administrators can't be suspended"),
	)
)]
#[put("/users/{id}/suspension")]
pub async fn suspend_user(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<UserId>,
	body: Option<web::Json<SuspendRequest>>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	let reason = body.and_then(|body| body.into_inner().reason);
	super::suspend_account(&state, id, reason.as_deref(), &by).await?;
	Ok(HttpResponse::Ok().json(account_view(&state, state.auth.profile(id).await?).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/users/{id}/suspension",
	tag = "provisioning",
	params(("id" = i64, Path, description = "User id")),
	responses(
		(status = 200, description = "Not suspended any more. Servers stay stopped until someone starts them.", body = AccountView),
		(status = 404, description = "Unknown user"),
	)
)]
#[delete("/users/{id}/suspension")]
pub async fn unsuspend_user(state: web::Data<AppState>, by: Provisioner, path: web::Path<UserId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	super::unsuspend_account(&state, id, &by).await?;
	Ok(HttpResponse::Ok().json(account_view(&state, state.auth.profile(id).await?).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/suspension",
	tag = "provisioning",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = SuspendRequest,
	responses(
		(status = 200, description = "Suspended; the server stops in the background. Repeating the call only updates the reason.", body = Suspension),
		(status = 404, description = "Unknown instance"),
	)
)]
#[put("/instances/{id}/suspension")]
pub async fn suspend_instance(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<InstanceId>,
	body: Option<web::Json<SuspendRequest>>,
) -> ApiResult<HttpResponse> {
	state.instances.refuse_when_hosted("server suspension")?;
	let id = path.into_inner();
	let reason = body.and_then(|body| body.into_inner().reason);
	if state.instances.suspend(id, reason.as_deref()).await? {
		let entry = NewActivity::new(id, by.actor(), Action::InstanceSuspend);
		state.activity.record(match &reason {
			Some(reason) => entry.details(reason.clone()),
			None => entry,
		});
		let instance = state.instances.get(id).await?;
		let mut body = format!("\"{}\" was stopped and can't start until the suspension is lifted.", instance.name);
		if let Some(reason) = reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
			body.push_str(&format!(" Reason: {reason}"));
		}
		super::notify(&state, instance.owner_id, "A server was suspended", &body).await;
	}
	announce_access(&state, None, &[id]).await;
	Ok(HttpResponse::Ok().json(state.instances.suspension(id).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/suspension",
	tag = "provisioning",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The server's own suspension is lifted. The body is the suspension that still applies through its owner's account, or null.", body = Option<Suspension>),
		(status = 404, description = "Unknown instance"),
	)
)]
#[delete("/instances/{id}/suspension")]
pub async fn unsuspend_instance(state: web::Data<AppState>, by: Provisioner, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	if state.instances.unsuspend(id).await? {
		state.activity.record(NewActivity::new(id, by.actor(), Action::InstanceUnsuspend));
	}
	announce_access(&state, None, &[id]).await;
	Ok(HttpResponse::Ok().json(state.instances.suspension(id).await?))
}
