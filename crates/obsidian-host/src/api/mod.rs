//! The agent's two HTTP APIs: billing (service token, on a private address) and panels
//! (per-account tokens, on the hosting network's gateway only).

mod auth;
mod billing;
mod openapi;
mod panel;

use actix_web::http::StatusCode;
use actix_web::{HttpResponse, ResponseError, web};
use serde::Serialize;
use utoipa::ToSchema;

pub use self::auth::{PanelAccount, ServiceAuth, ServiceToken};
pub use self::openapi::{BillingApi, PanelApi, document};
use crate::dns::DnsError;
use crate::host::HostError;
use crate::registry::RegistryError;

const BILLING_BODY_LIMIT: usize = 64 * 1024;
const PANEL_BODY_LIMIT: usize = 1024 * 1024;

#[derive(Debug, Serialize, ToSchema)]
pub struct ErrorBody {
	pub error: String,
	pub code: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Health {
	pub status: &'static str,
	pub version: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
	#[error(transparent)]
	Host(#[from] HostError),
	#[error("a valid bearer token is required")]
	Unauthorized,
}

impl From<RegistryError> for ApiError {
	fn from(error: RegistryError) -> Self {
		Self::Host(error.into())
	}
}

impl ApiError {
	fn code(&self) -> &'static str {
		match self {
			Self::Unauthorized => "unauthorized",
			Self::Host(error) => match error {
				HostError::Registry(RegistryError::NotFound(_)) => "not_found",
				HostError::Registry(RegistryError::SlugTaken(_)) => "slug_taken",
				HostError::Registry(RegistryError::SlugHeld(..)) => "slug_held",
				HostError::Registry(RegistryError::PortsExhausted { .. } | RegistryError::SubnetExhausted) | HostError::Dns(DnsError::RecordLimit { .. }) => "capacity",
				HostError::Registry(_) => "internal",
				HostError::Invalid(_) => "invalid",
				HostError::UnknownTier(_) => "unknown_tier",
				HostError::Conflict(_) => "conflict",
				HostError::Runtime(_) => "docker",
				HostError::Dns(_) => "dns",
			},
		}
	}
}

impl ResponseError for ApiError {
	fn status_code(&self) -> StatusCode {
		match self.code() {
			"unauthorized" => StatusCode::UNAUTHORIZED,
			"not_found" => StatusCode::NOT_FOUND,
			"slug_taken" | "slug_held" | "conflict" => StatusCode::CONFLICT,
			"capacity" => StatusCode::INSUFFICIENT_STORAGE,
			"invalid" | "unknown_tier" => StatusCode::UNPROCESSABLE_ENTITY,
			"docker" | "dns" => StatusCode::BAD_GATEWAY,
			_ => StatusCode::INTERNAL_SERVER_ERROR,
		}
	}

	fn error_response(&self) -> HttpResponse {
		let status = self.status_code();
		let error = if status == StatusCode::INTERNAL_SERVER_ERROR {
			tracing::error!(error = %self, "request failed");
			"internal error".to_owned()
		} else {
			if status.is_server_error() {
				tracing::warn!(error = %self, "request failed");
			}
			self.to_string()
		};
		HttpResponse::build(status).json(ErrorBody { error, code: self.code() })
	}
}

pub type ApiResult<T> = Result<T, ApiError>;

#[utoipa::path(get, path = "/api/v1/health", tag = "health", security(()), responses((status = 200, body = Health)))]
pub async fn health() -> HttpResponse {
	HttpResponse::Ok().json(Health { status: "ok", version: env!("CARGO_PKG_VERSION") })
}

fn json_config(limit: usize) -> web::JsonConfig {
	web::JsonConfig::default().limit(limit).error_handler(|error, _| {
		let body = ErrorBody { error: error.to_string(), code: "invalid" };
		actix_web::error::InternalError::from_response(error, HttpResponse::UnprocessableEntity().json(body)).into()
	})
}

pub fn configure_billing(cfg: &mut web::ServiceConfig) {
	cfg.app_data(json_config(BILLING_BODY_LIMIT)).route(obsidian_hosting_api::paths::HEALTH, web::get().to(health));
	billing::configure(cfg);
	openapi::configure_docs(cfg);
}

pub fn configure_panel(cfg: &mut web::ServiceConfig) {
	cfg.app_data(json_config(PANEL_BODY_LIMIT)).route(obsidian_hosting_api::paths::HEALTH, web::get().to(health));
	panel::configure(cfg);
}

#[cfg(test)]
mod tests;
