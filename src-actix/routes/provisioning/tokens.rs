use actix_web::{HttpResponse, delete, get, post, web};
use obsidian_auth::{NewServiceToken, ServiceTokenInfo};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::AdminUser;
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewServiceTokenRequest {
	/// Names the billing or provisioning system that will use the token.
	pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ServiceTokensView {
	pub tokens: Vec<ServiceTokenInfo>,
	/// True when `OBSIDIAN_SERVICE_TOKEN` sets a token that can't be revoked here.
	pub environment_token: bool,
}

#[utoipa::path(
	get,
	path = "/api/v1/service-tokens",
	tag = "provisioning",
	responses(
		(status = 200, description = "Service tokens, without their secrets", body = ServiceTokensView),
		(status = 403, description = "Administrator only"),
	)
)]
#[get("/service-tokens")]
pub async fn list_tokens(state: web::Data<AppState>, _admin: AdminUser) -> ApiResult<HttpResponse> {
	let tokens = state.auth.list_service_tokens().await?;
	Ok(HttpResponse::Ok().json(ServiceTokensView { tokens, environment_token: state.auth.has_pinned_service_token() }))
}

#[utoipa::path(
	post,
	path = "/api/v1/service-tokens",
	tag = "provisioning",
	request_body = NewServiceTokenRequest,
	responses(
		(status = 201, description = "Token created; the secret is shown only in this response", body = NewServiceToken),
		(status = 400, description = "Invalid name"),
		(status = 403, description = "Administrator only"),
	)
)]
#[post("/service-tokens")]
pub async fn create_token(
	state: web::Data<AppState>,
	admin: AdminUser,
	body: web::Json<NewServiceTokenRequest>,
) -> ApiResult<HttpResponse> {
	state.instances.refuse_when_hosted("service tokens")?;
	let token = state.auth.create_service_token(admin.id, &body.name).await?;
	Ok(HttpResponse::Created().json(token))
}

#[utoipa::path(
	delete,
	path = "/api/v1/service-tokens/{id}",
	tag = "provisioning",
	params(("id" = i64, Path, description = "Service token id")),
	responses(
		(status = 204, description = "Revoked"),
		(status = 403, description = "Administrator only"),
		(status = 404, description = "Unknown token"),
	)
)]
#[delete("/service-tokens/{id}")]
pub async fn revoke_token(state: web::Data<AppState>, admin: AdminUser, path: web::Path<i64>) -> ApiResult<HttpResponse> {
	state.auth.revoke_service_token(admin.id, path.into_inner()).await?;
	Ok(HttpResponse::NoContent().finish())
}
