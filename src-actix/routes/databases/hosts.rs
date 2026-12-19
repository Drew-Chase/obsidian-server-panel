use actix_web::{HttpResponse, delete, get, post, put, web};
use obsidian_databases::{DatabaseHost, DefaultLimit, HostCheck, HostInput};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::AdminUser;
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct DatabaseHostsView {
	pub hosts: Vec<DatabaseHost>,
	/// Databases a server may have unless an administrator sets its own limit.
	pub default_limit: DefaultLimit,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DefaultLimitUpdate {
	pub limit: u32,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_hosts)
		.service(add_host)
		.service(update_host)
		.service(remove_host)
		.service(check_host)
		.service(set_default_limit);
}

#[utoipa::path(
	get,
	path = "/api/v1/database-hosts",
	tag = "databases",
	responses(
		(status = 200, description = "MySQL and MariaDB hosts and the default per-server limit", body = DatabaseHostsView),
		(status = 403, description = "Administrator only"),
	)
)]
#[get("/database-hosts")]
pub async fn list_hosts(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<web::Json<DatabaseHostsView>> {
	Ok(web::Json(DatabaseHostsView {
		hosts: state.databases.hosts().await?,
		default_limit: state.databases.default_limit().await?,
	}))
}

#[utoipa::path(
	post,
	path = "/api/v1/database-hosts",
	tag = "databases",
	request_body = HostInput,
	responses(
		(status = 201, description = "Host saved after the panel signed in to it", body = DatabaseHost),
		(status = 400, description = "Missing or invalid field"),
		(status = 409, description = "Another host has this name"),
		(status = 502, description = "The panel could not sign in to the host"),
	)
)]
#[post("/database-hosts")]
pub async fn add_host(
	state: web::Data<AppState>,
	_admin: AdminUser,
	body: web::Json<HostInput>,
) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Created().json(state.databases.add_host(body.into_inner()).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/database-hosts/{id}",
	tag = "databases",
	params(("id" = i64, Path, description = "Host id")),
	request_body = HostInput,
	responses(
		(status = 200, description = "Host updated; omitting the password keeps the stored one", body = DatabaseHost),
		(status = 409, description = "The host comes from OBSIDIAN_DATABASE_HOST, or the name is taken"),
		(status = 502, description = "The panel could not sign in to the host"),
	)
)]
#[put("/database-hosts/{id}")]
pub async fn update_host(
	state: web::Data<AppState>,
	_admin: AdminUser,
	path: web::Path<i64>,
	body: web::Json<HostInput>,
) -> ApiResult<web::Json<DatabaseHost>> {
	Ok(web::Json(state.databases.update_host(path.into_inner(), body.into_inner()).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/database-hosts/{id}",
	tag = "databases",
	params(("id" = i64, Path, description = "Host id")),
	responses(
		(status = 204, description = "Host removed from the panel; nothing on it is touched"),
		(status = 409, description = "The host still holds databases or comes from OBSIDIAN_DATABASE_HOST"),
	)
)]
#[delete("/database-hosts/{id}")]
pub async fn remove_host(state: web::Data<AppState>, _admin: AdminUser, path: web::Path<i64>) -> ApiResult<HttpResponse> {
	state.databases.remove_host(path.into_inner()).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/database-hosts/{id}/check",
	tag = "databases",
	params(("id" = i64, Path, description = "Host id")),
	responses(
		(status = 200, description = "The panel signed in to the host", body = HostCheck),
		(status = 502, description = "The panel could not sign in to the host"),
	)
)]
#[post("/database-hosts/{id}/check")]
pub async fn check_host(
	state: web::Data<AppState>,
	_admin: AdminUser,
	path: web::Path<i64>,
) -> ApiResult<web::Json<HostCheck>> {
	Ok(web::Json(state.databases.check_host(path.into_inner()).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/database-limit",
	tag = "databases",
	request_body = DefaultLimitUpdate,
	responses(
		(status = 200, description = "Default number of databases per server", body = DefaultLimit),
		(status = 409, description = "OBSIDIAN_DATABASE_LIMIT sets it"),
	)
)]
#[put("/database-limit")]
pub async fn set_default_limit(
	state: web::Data<AppState>,
	_admin: AdminUser,
	body: web::Json<DefaultLimitUpdate>,
) -> ApiResult<web::Json<DefaultLimit>> {
	Ok(web::Json(state.databases.set_default_limit(body.limit).await?))
}
