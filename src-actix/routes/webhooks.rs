use actix_web::{HttpResponse, delete, get, patch, post, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_webhooks::{
	Author, NewWebhook, TestOutcome, Webhook, WebhookDelivery, WebhookEventInfo, WebhookPatch, WebhookPreview, WebhookPreviewRequest,
	WebhookTestRequest, event_catalog,
};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(webhook_events)
		.service(list_webhooks)
		.service(create_webhook)
		.service(preview_webhook)
		.service(update_webhook)
		.service(delete_webhook)
		.service(test_webhook)
		.service(webhook_deliveries);
}

fn author(user: &AuthUser) -> Author {
	Author { user_id: user.id, is_admin: user.is_admin }
}

#[utoipa::path(
	get,
	path = "/api/v1/webhooks/events",
	tag = "webhooks",
	responses((status = 200, description = "Events a webhook can send, with their default templates and variables", body = [WebhookEventInfo]))
)]
#[get("/webhooks/events")]
pub async fn webhook_events(_user: AuthUser) -> HttpResponse {
	HttpResponse::Ok().json(event_catalog())
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/webhooks",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id")),
	responses((status = 200, description = "Webhooks of the server", body = [Webhook]), (status = 403, description = "Missing settings.edit"))
)]
#[get("/instances/{id}/webhooks")]
pub async fn list_webhooks(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	Ok(HttpResponse::Ok().json(state.webhooks.list(id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/webhooks",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = NewWebhook,
	responses(
		(status = 201, description = "Webhook saved", body = Webhook),
		(status = 400, description = "Invalid address, events or template"),
		(status = 403, description = "Missing settings.edit, or a private address saved by someone who is not an administrator"),
		(status = 409, description = "The server has the most webhooks allowed"),
	)
)]
#[post("/instances/{id}/webhooks")]
pub async fn create_webhook(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<NewWebhook>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let webhook = state.webhooks.create(id, author(&user), body.into_inner()).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::WebhooksCreate).target(webhook.name.clone()));
	Ok(HttpResponse::Created().json(webhook))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/webhooks/preview",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = WebhookPreviewRequest,
	responses((status = 200, description = "The template rendered with sample values", body = WebhookPreview), (status = 400, description = "The template has an error"))
)]
#[post("/instances/{id}/webhooks/preview")]
pub async fn preview_webhook(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<WebhookPreviewRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let message = state.webhooks.preview(id, body.event, body.template.as_deref()).await?;
	Ok(HttpResponse::Ok().json(WebhookPreview { message }))
}

#[utoipa::path(
	patch,
	path = "/api/v1/instances/{id}/webhooks/{webhook}",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id"), ("webhook" = i64, Path, description = "Webhook id")),
	request_body = WebhookPatch,
	responses(
		(status = 200, description = "Webhook updated", body = Webhook),
		(status = 400, description = "Invalid address, events or template"),
		(status = 403, description = "Missing settings.edit, or a private address saved by someone who is not an administrator"),
		(status = 404, description = "No such webhook on this server"),
	)
)]
#[patch("/instances/{id}/webhooks/{webhook}")]
pub async fn update_webhook(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
	body: web::Json<WebhookPatch>,
) -> ApiResult<HttpResponse> {
	let (id, webhook) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let webhook = state.webhooks.update(id, webhook, author(&user), body.into_inner()).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::WebhooksUpdate).target(webhook.name.clone()));
	Ok(HttpResponse::Ok().json(webhook))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/webhooks/{webhook}",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id"), ("webhook" = i64, Path, description = "Webhook id")),
	responses((status = 204, description = "Webhook and its history removed"), (status = 404, description = "No such webhook on this server"))
)]
#[delete("/instances/{id}/webhooks/{webhook}")]
pub async fn delete_webhook(state: web::Data<AppState>, user: AuthUser, path: web::Path<(InstanceId, i64)>) -> ApiResult<HttpResponse> {
	let (id, webhook) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let removed = state.webhooks.delete(id, webhook).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::WebhooksDelete).target(removed.name));
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/webhooks/{webhook}/test",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id"), ("webhook" = i64, Path, description = "Webhook id")),
	request_body = WebhookTestRequest,
	responses(
		(status = 200, description = "The test was sent; `ok` says whether the service accepted it", body = WebhookDelivery),
		(status = 429, description = "The webhook sent too many messages in the last minute"),
	)
)]
#[post("/instances/{id}/webhooks/{webhook}/test")]
pub async fn test_webhook(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
	body: Option<web::Json<WebhookTestRequest>>,
) -> ApiResult<HttpResponse> {
	let (id, webhook) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let event = body.and_then(|body| body.into_inner().event);
	match state.webhooks.test(id, webhook, event).await? {
		TestOutcome::Sent(delivery) => Ok(HttpResponse::Ok().json(delivery)),
		TestOutcome::RateLimited => Err(ApiError::TooManyRequests),
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/webhooks/{webhook}/deliveries",
	tag = "webhooks",
	params(("id" = i64, Path, description = "Instance id"), ("webhook" = i64, Path, description = "Webhook id")),
	responses((status = 200, description = "The latest deliveries, newest first", body = [WebhookDelivery]), (status = 404, description = "No such webhook on this server"))
)]
#[get("/instances/{id}/webhooks/{webhook}/deliveries")]
pub async fn webhook_deliveries(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
) -> ApiResult<HttpResponse> {
	let (id, webhook) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	Ok(HttpResponse::Ok().json(state.webhooks.deliveries(id, webhook).await?))
}
