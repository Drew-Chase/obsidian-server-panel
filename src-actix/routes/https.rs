use actix_web::{HttpResponse, web};
use utoipa::OpenApi;

use crate::auth::AdminUser;
use crate::error::ApiResult;
use crate::https::status::{CertState, HttpsMode, HttpsView};
use crate::state::AppState;

#[derive(OpenApi)]
#[openapi(paths(get_https), components(schemas(HttpsView, HttpsMode, CertState)))]
pub struct HttpsApi;

#[utoipa::path(
	get,
	path = "/api/v1/settings/https",
	tag = "settings",
	responses(
		(status = 200, description = "Built-in HTTPS and its certificate. Set through `OBSIDIAN_ACME_*`, so read-only", body = HttpsView),
		(status = 403, description = "Administrator only")
	)
)]
pub async fn get_https(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(state.https.view()))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(web::resource("/settings/https").route(web::get().to(get_https)));
}
