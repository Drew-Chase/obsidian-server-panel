use serde::Serialize;
use sqlx::FromRow;

use crate::TokenScope;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AuthUser {
	pub id: i64,
	pub username: String,
	/// False for a limited API token even when its owner is an administrator.
	pub is_admin: bool,
	/// An administrator requires two-factor and this user has not set it up, so only enrolment is allowed.
	pub two_factor_pending: bool,
	/// Set when the request used an API token limited to some permissions or servers.
	#[sqlx(skip)]
	#[serde(skip)]
	pub scope: Option<TokenScope>,
}

impl AuthUser {
	pub fn is_limited(&self) -> bool {
		self.scope.is_some()
	}
}
