use actix_web::{HttpResponse, delete, get, put, web};
use futures_util::future::join_all;
use obsidian_auth::{AccountSpec, Provisioned, UserProfile};
use obsidian_common::CommonError;

use super::{AccountView, SuspendRequest, account_view};
use crate::auth::Provisioner;
use crate::error::ApiResult;
use crate::routes::instances::crud::{DeleteQuery, remove_server};
use crate::state::AppState;

const REMOVAL_REASON: &str = "The account is being removed";

async fn by_external_id(state: &AppState, external_id: &str) -> ApiResult<UserProfile> {
	state
		.auth
		.user_by_external_id(external_id)
		.await?
		.ok_or_else(|| CommonError::NotFound(format!("account {external_id}")).into())
}

#[utoipa::path(
	get,
	path = "/api/v1/provisioning/accounts",
	tag = "provisioning",
	responses(
		(status = 200, description = "Every account with the servers it owns", body = Vec<AccountView>),
		(status = 403, description = "Administrator or service token only"),
	)
)]
#[get("/provisioning/accounts")]
pub async fn list_accounts(state: web::Data<AppState>, _by: Provisioner) -> ApiResult<HttpResponse> {
	let mut accounts = Vec::new();
	for profile in state.auth.list_users().await? {
		accounts.push(account_view(&state, profile).await?);
	}
	Ok(HttpResponse::Ok().json(accounts))
}

#[utoipa::path(
	get,
	path = "/api/v1/provisioning/accounts/{external_id}",
	tag = "provisioning",
	params(("external_id" = String, Path, description = "The billing system's id for the account")),
	responses(
		(status = 200, description = "The account and the servers it owns", body = AccountView),
		(status = 404, description = "No account has this external id"),
	)
)]
#[get("/provisioning/accounts/{external_id}")]
pub async fn get_account(state: web::Data<AppState>, _by: Provisioner, path: web::Path<String>) -> ApiResult<HttpResponse> {
	let profile = by_external_id(&state, &path).await?;
	Ok(HttpResponse::Ok().json(account_view(&state, profile).await?))
}

#[utoipa::path(
	put,
	path = "/api/v1/provisioning/accounts/{external_id}",
	tag = "provisioning",
	params(("external_id" = String, Path, description = "The billing system's id for the account")),
	request_body = AccountSpec,
	responses(
		(status = 201, description = "Account created", body = AccountView),
		(status = 200, description = "Account already existed and now matches the request", body = AccountView),
		(status = 400, description = "Invalid username, email, password or external id"),
		(status = 409, description = "The username or email belongs to another account, or the username differs from the existing account's"),
	)
)]
#[put("/provisioning/accounts/{external_id}")]
pub async fn put_account(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<String>,
	web::Json(spec): web::Json<AccountSpec>,
) -> ApiResult<HttpResponse> {
	let provisioned = state.auth.provision_account(&path, &spec, &by.label()).await?;
	Ok(match provisioned {
		Provisioned::Created(profile) => HttpResponse::Created().json(account_view(&state, profile).await?),
		Provisioned::Updated(profile) => {
			crate::ws::access_changed(&state.bus, profile.id);
			HttpResponse::Ok().json(account_view(&state, profile).await?)
		}
	})
}

#[utoipa::path(
	delete,
	path = "/api/v1/provisioning/accounts/{external_id}",
	tag = "provisioning",
	params(("external_id" = String, Path, description = "The billing system's id for the account"), DeleteQuery),
	responses(
		(status = 204, description = "The account and its servers are gone, or never existed. Waits for running servers to stop."),
		(status = 409, description = "The account is an administrator, or a server is busy with a backup or restore"),
	)
)]
#[delete("/provisioning/accounts/{external_id}")]
pub async fn delete_account(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<String>,
	query: web::Query<DeleteQuery>,
) -> ApiResult<HttpResponse> {
	let Some(profile) = state.auth.user_by_external_id(&path).await? else {
		return Ok(HttpResponse::NoContent().finish());
	};
	if profile.is_admin {
		return Err(CommonError::Conflict("administrator accounts can't be removed through provisioning".into()).into());
	}
	// Suspending first keeps the account from starting or creating servers while they are removed.
	state.auth.suspend_user(profile.id, Some(REMOVAL_REASON), &by.label()).await?;
	let servers = state.instances.owned_by(profile.id).await?;
	for outcome in join_all(servers.iter().map(|id| state.instances.halt(*id))).await {
		if let Err(error) = outcome {
			tracing::warn!(%error, user = profile.id, "a server of a removed account did not stop in time");
		}
	}
	for id in &servers {
		let instance = state.instances.get(*id).await?;
		remove_server(&state, &instance, query.backups, by.actor()).await?;
	}
	state.auth.deprovision_account(profile.id, &by.label()).await?;
	crate::ws::access_changed(&state.bus, profile.id);
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	put,
	path = "/api/v1/provisioning/accounts/{external_id}/suspension",
	tag = "provisioning",
	params(("external_id" = String, Path, description = "The billing system's id for the account")),
	request_body = SuspendRequest,
	responses(
		(status = 200, description = "Suspended; its servers stop in the background. Repeating the call only updates the reason.", body = AccountView),
		(status = 404, description = "No account has this external id"),
		(status = 409, description = "Administrators can't be suspended"),
	)
)]
#[put("/provisioning/accounts/{external_id}/suspension")]
pub async fn suspend_account(
	state: web::Data<AppState>,
	by: Provisioner,
	path: web::Path<String>,
	body: Option<web::Json<SuspendRequest>>,
) -> ApiResult<HttpResponse> {
	let profile = by_external_id(&state, &path).await?;
	let reason = body.and_then(|body| body.into_inner().reason);
	super::suspend_account(&state, profile.id, reason.as_deref(), &by).await?;
	Ok(HttpResponse::Ok().json(account_view(&state, state.auth.profile(profile.id).await?).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/provisioning/accounts/{external_id}/suspension",
	tag = "provisioning",
	params(("external_id" = String, Path, description = "The billing system's id for the account")),
	responses(
		(status = 200, description = "Not suspended any more. Servers stay stopped until someone starts them.", body = AccountView),
		(status = 404, description = "No account has this external id"),
	)
)]
#[delete("/provisioning/accounts/{external_id}/suspension")]
pub async fn unsuspend_account(state: web::Data<AppState>, by: Provisioner, path: web::Path<String>) -> ApiResult<HttpResponse> {
	let profile = by_external_id(&state, &path).await?;
	super::unsuspend_account(&state, profile.id, &by).await?;
	Ok(HttpResponse::Ok().json(account_view(&state, state.auth.profile(profile.id).await?).await?))
}
