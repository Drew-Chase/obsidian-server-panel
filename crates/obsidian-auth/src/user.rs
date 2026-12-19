use serde::Serialize;
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AuthUser {
	pub id: i64,
	pub username: String,
	pub is_admin: bool,
	/// An administrator requires two-factor and this user has not set it up, so only enrolment is allowed.
	pub two_factor_pending: bool,
}
