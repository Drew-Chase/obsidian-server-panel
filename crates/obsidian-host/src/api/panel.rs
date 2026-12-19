use std::time::Duration;

use actix_governor::{Governor, GovernorConfigBuilder};
use actix_web::{HttpResponse, web};
use obsidian_hosting_api::paths::panel;
use obsidian_hosting_api::{AccountInfo, RouteSet, RouteStatusReport};

use super::{ApiResult, ErrorBody, PanelAccount};
use crate::host::Host;

/// Each account container has its own address, so this limits one panel without touching others.
const REQUEST_INTERVAL: Duration = Duration::from_millis(250);
const BURST: u32 = 40;

pub fn configure(cfg: &mut web::ServiceConfig) {
	let limit = GovernorConfigBuilder::default().period(REQUEST_INTERVAL).burst_size(BURST).finish().expect("the panel API rate limit is valid");
	cfg.service(
		web::scope("")
			.wrap(Governor::new(&limit))
			.route(panel::ROUTES, web::put().to(put_routes))
			.route(panel::ROUTE_STATUS, web::get().to(route_status))
			.route(panel::ACCOUNT, web::get().to(account)),
	);
}

#[utoipa::path(
	put,
	path = "/api/v1/panel/routes",
	tag = "panel",
	request_body = RouteSet,
	responses(
		(status = 200, description = "Stored; it replaces the previous set", body = RouteStatusReport),
		(status = 401, body = ErrorBody),
		(status = 422, description = "The set is not valid, and the previous one stays", body = ErrorBody),
		(status = 429, description = "Too many requests from this panel"),
	)
)]
async fn put_routes(PanelAccount(account): PanelAccount, host: web::Data<Host>, routes: web::Json<RouteSet>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.push_routes(&account, &routes).await?))
}

#[utoipa::path(get, path = "/api/v1/panel/routes/status", tag = "panel", responses((status = 200, body = RouteStatusReport), (status = 401, body = ErrorBody)))]
async fn route_status(PanelAccount(account): PanelAccount, host: web::Data<Host>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.route_report(&account).await?))
}

#[utoipa::path(get, path = "/api/v1/panel/account", tag = "panel", responses((status = 200, body = AccountInfo), (status = 401, body = ErrorBody)))]
async fn account(PanelAccount(account): PanelAccount, host: web::Data<Host>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.account_info(&account).await?))
}
