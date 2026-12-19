//! Resource limits per user and per server, server addresses (slugs), and the host agent's routing table.

use actix_web::{HttpResponse, get, post, put, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId, UserId};
use obsidian_hosting_api::RouteStatusReport;
use obsidian_instances::{ALIAS_DAYS, ResourceLimits};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, OpenApi, ToSchema};

use crate::auth::{AdminUser, AuthUser, Provisioner, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(user_limits)
		.service(set_user_limits)
		.service(set_instance_limits)
		.service(check_slug)
		.service(instance_slug)
		.service(sync_routes);
}

#[derive(OpenApi)]
#[openapi(
	paths(user_limits, set_user_limits, set_instance_limits, check_slug, instance_slug, sync_routes),
	components(schemas(ResourceLimits, SlugCheck, SlugView, RouteStatusReport, crate::hosting::HostingInfo)),
	tags((name = "hosting", description = "Memory and disk limits, server addresses and the host agent's routes"))
)]
pub struct HostingApi;

#[utoipa::path(
	get,
	path = "/api/v1/users/{id}/limits",
	tag = "hosting",
	params(("id" = i64, Path, description = "User id")),
	responses(
		(status = 200, description = "The memory and disk limits covering every server the user owns", body = ResourceLimits),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[get("/users/{id}/limits")]
pub async fn user_limits(state: web::Data<AppState>, _by: Provisioner, path: web::Path<UserId>) -> ApiResult<web::Json<ResourceLimits>> {
	Ok(web::Json(state.instances.user_limits(path.into_inner()).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/users/{id}/limits",
	tag = "hosting",
	params(("id" = i64, Path, description = "User id")),
	request_body = ResourceLimits,
	responses(
		(status = 200, description = "Stored; running servers keep their memory until they restart", body = ResourceLimits),
		(status = 400, description = "A limit is zero or too large"),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[put("/users/{id}/limits")]
pub async fn set_user_limits(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<UserId>,
	web::Json(limits): web::Json<ResourceLimits>,
) -> ApiResult<web::Json<ResourceLimits>> {
	let user = path.into_inner();
	let stored = state.instances.set_user_limits(user, limits).await?;
	let details = json!({ "by": by.label(), "user": user, "limits": stored }).to_string();
	state.auth.record_event(by.user_id(), "resource_limits_changed", None, Some(&details)).await?;
	crate::hosting::refresh();
	Ok(web::Json(stored))
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/limits",
	tag = "hosting",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ResourceLimits,
	responses(
		(status = 200, description = "Stored; the server keeps its memory until it restarts", body = ResourceLimits),
		(status = 400, description = "A limit is zero or too large"),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[put("/instances/{id}/limits")]
pub async fn set_instance_limits(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<InstanceId>,
	web::Json(limits): web::Json<ResourceLimits>,
) -> ApiResult<web::Json<ResourceLimits>> {
	let id = path.into_inner();
	let instance = state.instances.set_limits(id, limits).await?;
	let details = json!({ "by": by.label(), "instance": id, "limits": limits }).to_string();
	state.auth.record_event(by.user_id(), "resource_limits_changed", None, Some(&details)).await?;
	crate::hosting::refresh();
	Ok(web::Json(ResourceLimits { memory_limit_mb: instance.memory_limit_mb, disk_limit_gb: instance.disk_limit_gb }))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct SlugQuery {
	pub slug: String,
	/// The server being renamed, whose own slug and aliases count as free.
	pub instance_id: Option<InstanceId>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SlugCheck {
	/// The slug as it would be stored.
	pub slug: String,
	pub available: bool,
	/// Why it cannot be used.
	pub reason: Option<String>,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/slug-check",
	tag = "hosting",
	params(SlugQuery),
	responses((status = 200, description = "Whether a server address can be used", body = SlugCheck))
)]
#[get("/instances/slug-check")]
pub async fn check_slug(state: web::Data<AppState>, user: AuthUser, query: web::Query<SlugQuery>) -> ApiResult<web::Json<SlugCheck>> {
	if let Some(id) = query.instance_id {
		require_instance_perm(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	}
	let slug = query.slug.trim().to_ascii_lowercase();
	Ok(web::Json(match state.instances.check_slug(&slug, query.instance_id).await {
		Ok(slug) => SlugCheck { slug: slug.to_string(), available: true, reason: None },
		Err(CommonError::Invalid(reason) | CommonError::Conflict(reason)) => SlugCheck { slug, available: false, reason: Some(reason) },
		Err(error) => return Err(error.into()),
	}))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SlugView {
	pub slug: String,
	/// Earlier slugs that still lead to the server, newest first. Each lasts `alias_days` after the rename.
	pub aliases: Vec<String>,
	pub alias_days: i64,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/slug",
	tag = "hosting",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The server's address and the earlier ones that still work", body = SlugView),
		(status = 403, description = "No access to this instance"),
	)
)]
#[get("/instances/{id}/slug")]
pub async fn instance_slug(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<SlugView>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::empty()).await?;
	let slug = state.instances.get(id).await?.slug;
	Ok(web::Json(SlugView { slug, aliases: state.instances.slug_aliases(id).await?, alias_days: ALIAS_DAYS }))
}

#[utoipa::path(
	post,
	path = "/api/v1/hosting/routes/sync",
	tag = "hosting",
	responses(
		(status = 200, description = "The routing table was sent to the host agent, with its answer", body = RouteStatusReport),
		(status = 403, description = "Administrator only"),
		(status = 409, description = "This panel has no host agent"),
	)
)]
#[post("/hosting/routes/sync")]
pub async fn sync_routes(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.instances.sync_routes().await?))
}
