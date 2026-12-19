//! The provisioning API a billing system drives: accounts, their limits and suspension. Every call can be repeated
//! safely. Administrators may call it too, and the panel's own suspend buttons use it.

pub mod accounts;
pub mod suspension;
pub mod tokens;

use actix_web::web;
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::UserProfile;
use obsidian_common::{InstanceId, UserId};
use obsidian_instances::Suspension;
use obsidian_runner::RunState;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use crate::auth::Provisioner;
use crate::error::ApiResult;
use crate::state::AppState;

const NOTIFICATION_KIND: &str = "account.suspension";

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(accounts::list_accounts)
		.service(accounts::get_account)
		.service(accounts::put_account)
		.service(accounts::delete_account)
		.service(accounts::suspend_account)
		.service(accounts::unsuspend_account)
		.service(suspension::suspend_user)
		.service(suspension::unsuspend_user)
		.service(suspension::suspend_instance)
		.service(suspension::unsuspend_instance)
		.service(tokens::list_tokens)
		.service(tokens::create_token)
		.service(tokens::revoke_token);
}

#[derive(OpenApi)]
#[openapi(
	paths(
		accounts::list_accounts,
		accounts::get_account,
		accounts::put_account,
		accounts::delete_account,
		accounts::suspend_account,
		accounts::unsuspend_account,
		suspension::suspend_user,
		suspension::unsuspend_user,
		suspension::suspend_instance,
		suspension::unsuspend_instance,
		tokens::list_tokens,
		tokens::create_token,
		tokens::revoke_token,
	),
	components(schemas(
		AccountView,
		AccountServer,
		SuspendRequest,
		obsidian_auth::AccountSpec,
		obsidian_auth::ServiceTokenInfo,
		obsidian_auth::NewServiceToken,
		obsidian_instances::Suspension,
		obsidian_instances::SuspensionScope,
		tokens::NewServiceTokenRequest,
		tokens::ServiceTokensView,
	)),
	tags((
		name = "provisioning",
		description = "Accounts, limits and suspension for billing systems. Send a service token as `Authorization: Bearer <token>`; administrators may call these routes too."
	))
)]
pub struct ProvisioningApi;

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct SuspendRequest {
	/// Shown to the account's user and members of its servers.
	#[serde(default)]
	pub reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountServer {
	pub id: InstanceId,
	pub name: String,
	pub port: u16,
	#[schema(value_type = String)]
	pub state: RunState,
	pub suspension: Option<Suspension>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountView {
	#[serde(flatten)]
	pub profile: UserProfile,
	/// Servers the account owns.
	pub servers: Vec<AccountServer>,
}

pub(crate) async fn account_view(state: &AppState, profile: UserProfile) -> ApiResult<AccountView> {
	let mut servers = Vec::new();
	for id in state.instances.owned_by(profile.id).await? {
		let instance = state.instances.get(id).await?;
		servers.push(AccountServer {
			id,
			name: instance.name,
			port: instance.port,
			state: state.instances.status(id).await?.state,
			suspension: state.instances.suspension(id).await?,
		});
	}
	Ok(AccountView { profile, servers })
}

/// Suspends an account and stops its servers in the background.
pub(crate) async fn suspend_account(state: &AppState, id: UserId, reason: Option<&str>, by: &Provisioner) -> ApiResult<()> {
	let newly = state.auth.suspend_user(id, reason, &by.label()).await?;
	let servers = state.instances.owned_by(id).await?;
	if newly {
		for server in &servers {
			state.activity.record(NewActivity::new(*server, by.actor(), Action::InstanceSuspend).details("Account suspended"));
		}
		let body = match reason.map(str::trim).filter(|reason| !reason.is_empty()) {
			Some(reason) => format!("Your servers were stopped and can't start until it is lifted. Reason: {reason}"),
			None => "Your servers were stopped and can't start until it is lifted.".to_owned(),
		};
		notify(state, id, "Your account was suspended", &body).await;
	}
	state.instances.halt_in_background(servers.clone());
	announce_access(state, Some(id), &servers).await;
	Ok(())
}

pub(crate) async fn unsuspend_account(state: &AppState, id: UserId, by: &Provisioner) -> ApiResult<()> {
	if !state.auth.unsuspend_user(id, &by.label()).await? {
		return Ok(());
	}
	let servers = state.instances.owned_by(id).await?;
	for server in &servers {
		state.activity.record(NewActivity::new(*server, by.actor(), Action::InstanceUnsuspend).details("Account suspension lifted"));
		state.instances.rest(*server).await;
	}
	notify(state, id, "Your account suspension was lifted", "Your servers can be started again.").await;
	announce_access(state, Some(id), &servers).await;
	Ok(())
}

pub(crate) async fn notify(state: &AppState, user: UserId, title: &str, body: &str) {
	if let Err(error) = state.auth.notify(user, NOTIFICATION_KIND, title, body).await {
		tracing::warn!(%error, user, "could not send the suspension notification");
	}
}

/// Makes open WebSocket connections of everyone involved re-check what they may see.
pub(crate) async fn announce_access(state: &AppState, user: Option<UserId>, servers: &[InstanceId]) {
	let mut users: Vec<UserId> = user.into_iter().collect();
	for server in servers {
		let audience: Vec<UserId> = sqlx::query_scalar(
			"SELECT owner_id FROM instances WHERE id = ? UNION SELECT user_id FROM instance_members WHERE instance_id = ?",
		)
		.bind(server)
		.bind(server)
		.fetch_all(state.db.pool())
		.await
		.unwrap_or_default();
		users.extend(audience);
	}
	users.sort_unstable();
	users.dedup();
	for user in users {
		crate::ws::access_changed(&state.bus, user);
	}
}
