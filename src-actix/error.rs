use actix_web::http::StatusCode;
use actix_web::{HttpResponse, ResponseError};
use obsidian_common::CommonError;
use serde_json::json;

pub type ApiResult<T> = Result<T, ApiError>;

/// Lets the web UI tell an enrolment hold apart from an ordinary permission error.
const TWO_FACTOR_SETUP_CODE: &str = "two_factor_setup_required";

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
	#[error("authentication required")]
	Unauthorized,
	#[error("{0}")]
	BadGateway(String),
	#[error("too many attempts, wait a minute and try again")]
	TooManyRequests,
	/// Answered with 424 rather than a 5xx, because reverse proxies may replace a 5xx body and hide the reason.
	#[error("{0}")]
	Upstream(String),
	#[error("an administrator requires two-factor authentication; set it up to continue")]
	TwoFactorSetupRequired,
	#[error(transparent)]
	Common(#[from] CommonError),
}

impl From<sqlx::Error> for ApiError {
	fn from(error: sqlx::Error) -> Self {
		Self::Common(error.into())
	}
}

impl ResponseError for ApiError {
	fn status_code(&self) -> StatusCode {
		match self {
			Self::Unauthorized | Self::Common(CommonError::Unauthorized(_)) => StatusCode::UNAUTHORIZED,
			Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
			Self::BadGateway(_) => StatusCode::BAD_GATEWAY,
			Self::Upstream(_) => StatusCode::FAILED_DEPENDENCY,
			Self::Common(CommonError::NotFound(_)) => StatusCode::NOT_FOUND,
			Self::Common(CommonError::Invalid(_)) => StatusCode::BAD_REQUEST,
			Self::TwoFactorSetupRequired | Self::Common(CommonError::Forbidden(_)) => StatusCode::FORBIDDEN,
			Self::Common(CommonError::Conflict(_) | CommonError::Cancelled) => StatusCode::CONFLICT,
			Self::Common(CommonError::NotImplemented(_)) => StatusCode::NOT_IMPLEMENTED,
			Self::Common(CommonError::Unavailable(_)) => StatusCode::BAD_GATEWAY,
			Self::Common(CommonError::InsufficientStorage(_)) => StatusCode::INSUFFICIENT_STORAGE,
			Self::Common(CommonError::Io(error)) if error.kind() == std::io::ErrorKind::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
			Self::Common(_) => StatusCode::INTERNAL_SERVER_ERROR,
		}
	}

	fn error_response(&self) -> HttpResponse {
		let status = self.status_code();
		let message = if status == StatusCode::INTERNAL_SERVER_ERROR {
			tracing::error!(error = %self, "request failed");
			"internal server error".to_owned()
		} else {
			self.to_string()
		};
		if matches!(self, Self::TwoFactorSetupRequired) {
			return HttpResponse::build(status).json(json!({ "error": message, "code": TWO_FACTOR_SETUP_CODE }));
		}
		HttpResponse::build(status).json(json!({ "error": message }))
	}
}
