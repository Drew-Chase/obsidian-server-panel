use obsidian_auth::{AuthUser, Permission};
use obsidian_common::{CommonError, InstanceId};

use crate::error::ApiResult;
use crate::state::AppState;

pub async fn require_instance_perm(
	state: &AppState,
	user: &AuthUser,
	instance: InstanceId,
	permission: Permission,
) -> ApiResult<()> {
	let granted = state.auth.instance_permission(user, instance).await?;
	if granted.contains(permission) {
		return Ok(());
	}
	Err(CommonError::Forbidden(format!("missing permission {}", permission.names().join(", "))).into())
}

/// Owner-only actions have no permission of their own, so a token limited to some permissions or servers can't take them.
pub fn refuse_limited_token(user: &AuthUser, action: &str) -> ApiResult<()> {
	if user.is_limited() {
		return Err(CommonError::Forbidden(format!("a limited API token can't {action}")).into());
	}
	Ok(())
}
