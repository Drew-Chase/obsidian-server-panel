use std::collections::BTreeMap;

use actix_web::{HttpResponse, web};
use obsidian_hosting_api::paths::billing;
use obsidian_hosting_api::{AccountSlug, AccountSpec, PublishedPort, Tier};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{ApiResult, ErrorBody, ServiceAuth};
use crate::accounts::AccountChange;
use crate::host::{AccountView, Host};
use crate::ports::PortPool;

#[derive(Debug, Deserialize, ToSchema)]
pub struct TierRequest {
	pub tier: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RenameRequest {
	/// The new account name. The old one is held for seven days, for this account only.
	pub slug: String,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DeleteQuery {
	/// Also delete the account's data volume. Without it the volume stays on the host.
	#[serde(default)]
	pub remove_volume: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountPorts {
	#[schema(value_type = String)]
	pub account: AccountSlug,
	pub ports: Vec<PublishedPort>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PortUsage {
	#[schema(value_type = String, example = "30000-30999")]
	pub pool: PortPool,
	pub total: usize,
	pub used: usize,
	pub free: usize,
	pub accounts: Vec<AccountPorts>,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.route(billing::ACCOUNTS, web::post().to(create))
		.route(billing::ACCOUNTS, web::get().to(list))
		.route(billing::ACCOUNT, web::get().to(get))
		.route(billing::ACCOUNT, web::delete().to(delete))
		.route(billing::ACCOUNT_TIER, web::put().to(tier))
		.route(billing::ACCOUNT_SUSPEND, web::post().to(suspend))
		.route(billing::ACCOUNT_RESUME, web::post().to(resume))
		.route(billing::ACCOUNT_RENAME, web::post().to(rename))
		.route(billing::TIERS, web::get().to(tiers))
		.route(billing::PORTS, web::get().to(ports));
}

#[utoipa::path(
	post,
	path = "/api/v1/accounts",
	tag = "accounts",
	request_body = AccountSpec,
	responses(
		(status = 201, description = "Created, with its container started", body = AccountView),
		(status = 200, description = "The account already existed on this tier; a missing container was created", body = AccountView),
		(status = 409, description = "The name is taken, held, or the account exists on another tier", body = ErrorBody),
		(status = 422, description = "The name or admin is not valid, or the tier is unknown", body = ErrorBody),
		(status = 502, description = "Docker or DNS failed; repeat the request to finish", body = ErrorBody),
		(status = 507, description = "No ports, addresses or DNS records are left", body = ErrorBody),
	)
)]
async fn create(_: ServiceAuth, host: web::Data<Host>, spec: web::Json<AccountSpec>) -> ApiResult<HttpResponse> {
	let (view, created) = host.create_account(&spec).await?;
	Ok(if created { HttpResponse::Created().json(view) } else { HttpResponse::Ok().json(view) })
}

#[utoipa::path(get, path = "/api/v1/accounts", tag = "accounts", responses((status = 200, body = Vec<AccountView>)))]
async fn list(_: ServiceAuth, host: web::Data<Host>) -> ApiResult<HttpResponse> {
	let mut views = Vec::new();
	for account in host.registry.accounts().await? {
		views.push(host.view(&account).await?);
	}
	Ok(HttpResponse::Ok().json(views))
}

#[utoipa::path(
	get,
	path = "/api/v1/accounts/{slug}",
	tag = "accounts",
	params(("slug" = String, Path)),
	responses((status = 200, body = AccountView), (status = 404, body = ErrorBody))
)]
async fn get(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>) -> ApiResult<HttpResponse> {
	let account = host.registry.account(&slug).await?;
	Ok(HttpResponse::Ok().json(host.view(&account).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/accounts/{slug}",
	tag = "accounts",
	params(("slug" = String, Path), DeleteQuery),
	responses(
		(status = 204, description = "Deleted, or already deleted within the hold"),
		(status = 404, body = ErrorBody),
		(status = 502, body = ErrorBody),
	)
)]
async fn delete(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>, query: web::Query<DeleteQuery>) -> ApiResult<HttpResponse> {
	host.delete(&slug, query.remove_volume).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	put,
	path = "/api/v1/accounts/{slug}/tier",
	tag = "accounts",
	params(("slug" = String, Path)),
	request_body = TierRequest,
	responses(
		(status = 200, description = "Changed. `restarted` says whether the running panel and its servers were restarted", body = AccountChange),
		(status = 404, body = ErrorBody),
		(status = 422, body = ErrorBody),
		(status = 507, description = "The port pool cannot cover the new tier", body = ErrorBody),
	)
)]
async fn tier(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>, body: web::Json<TierRequest>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.change_tier(&slug, &body.tier).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/accounts/{slug}/suspend",
	tag = "accounts",
	params(("slug" = String, Path)),
	responses((status = 200, description = "Stopped, unrouted and removed from DNS", body = AccountView), (status = 404, body = ErrorBody))
)]
async fn suspend(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.suspend(&slug).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/accounts/{slug}/resume",
	tag = "accounts",
	params(("slug" = String, Path)),
	responses((status = 200, description = "Started, routed and back in DNS", body = AccountView), (status = 404, body = ErrorBody))
)]
async fn resume(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.resume(&slug).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/accounts/{slug}/rename",
	tag = "accounts",
	params(("slug" = String, Path)),
	request_body = RenameRequest,
	responses(
		(status = 200, description = "Renamed. The container is recreated under the new name with the same data", body = AccountChange),
		(status = 404, body = ErrorBody),
		(status = 409, body = ErrorBody),
		(status = 422, body = ErrorBody),
	)
)]
async fn rename(_: ServiceAuth, host: web::Data<Host>, slug: web::Path<String>, body: web::Json<RenameRequest>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(host.rename(&slug, &body.slug).await?))
}

#[utoipa::path(get, path = "/api/v1/tiers", tag = "tiers", responses((status = 200, body = Vec<Tier>)))]
async fn tiers(_: ServiceAuth, host: web::Data<Host>) -> HttpResponse {
	HttpResponse::Ok().json(host.tiers.all())
}

#[utoipa::path(get, path = "/api/v1/ports", tag = "ports", responses((status = 200, body = PortUsage)))]
async fn ports(_: ServiceAuth, host: web::Data<Host>) -> ApiResult<HttpResponse> {
	let pool = host.settings.config.docker.port_pool;
	let names: BTreeMap<i64, AccountSlug> = host.registry.accounts().await?.into_iter().map(|account| (account.id, account.slug)).collect();
	let leases = host.registry.leases().await?;
	let used = leases.iter().filter(|lease| pool.contains(lease.port.port)).count();
	let mut accounts: BTreeMap<i64, Vec<PublishedPort>> = BTreeMap::new();
	for lease in leases {
		accounts.entry(lease.account_id).or_default().push(lease.port);
	}
	let accounts = accounts.into_iter().filter_map(|(id, ports)| Some(AccountPorts { account: names.get(&id)?.clone(), ports })).collect();
	Ok(HttpResponse::Ok().json(PortUsage { pool, total: pool.len(), used, free: pool.len() - used, accounts }))
}
