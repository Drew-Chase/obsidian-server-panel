use std::time::Duration;

use actix_web::{HttpResponse, get, post, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_instances::{BanOptions, PlayerAction};

use super::dto::{IpBanRequest, IpPardonRequest, PlayerLookupQuery, PlayerNameRequest};
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

fn ban_options(reason: Option<String>, duration_secs: Option<u64>) -> BanOptions {
	BanOptions { reason, duration: duration_secs.map(Duration::from_secs) }
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/players",
	tag = "instances",
	responses((status = 200, description = "Known players with online, op, whitelist and ban state", body = [obsidian_instances::Player]))
)]
#[get("/instances/{id}/players")]
pub async fn list_players(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONSOLE_READ).await?;
	Ok(HttpResponse::Ok().json(state.instances.players(id).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/players/lookup",
	tag = "instances",
	params(("name" = String, Query, description = "The player name to resolve")),
	responses(
		(status = 200, description = "The canonical name and UUID, from the server's user cache, Mojang, or derived for an offline-mode server", body = obsidian_instances::PlayerLookup),
		(status = 404, description = "No such Minecraft account"),
		(status = 409, description = "Mojang is unreachable or rate limiting lookups"),
	)
)]
#[get("/instances/{id}/players/lookup")]
pub async fn player_lookup(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	query: web::Query<PlayerLookupQuery>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::PLAYERS_MANAGE).await?;
	Ok(HttpResponse::Ok().json(state.instances.lookup_player(id, &query.name).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/players/{action}",
	tag = "instances",
	request_body = PlayerNameRequest,
	params(("action" = PlayerAction, Path, description = "op, deop, whitelist, unwhitelist, kick, ban or pardon")),
	responses((status = 204, description = "Player action applied"))
)]
#[post("/instances/{id}/players/{action}")]
pub async fn player_action(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	body: web::Json<PlayerNameRequest>,
) -> ApiResult<HttpResponse> {
	let (id, action) = path.into_inner();
	let action = action.parse::<PlayerAction>()
		.map_err(|_| ApiError::from(CommonError::Invalid("unknown player action".into())))?;
	require_instance_perm(&state, &user, id, Permission::PLAYERS_MANAGE).await?;
	let body = body.into_inner();
	let options = ban_options(body.reason, body.duration_secs);
	state.instances.player_action(id, &body.name, action, options).await?;
	let entry = NewActivity::new(id, user.actor(), Action::PlayersManage).target(body.name.trim());
	state.activity.record(entry.details(describe(action)));
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/ip-bans",
	tag = "instances",
	responses((status = 200, description = "Active IP bans", body = [obsidian_instances::IpBan]))
)]
#[get("/instances/{id}/ip-bans")]
pub async fn list_ip_bans(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::PLAYERS_MANAGE).await?;
	Ok(HttpResponse::Ok().json(state.instances.ip_bans(id).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/ip-bans",
	tag = "instances",
	request_body = IpBanRequest,
	responses((status = 204, description = "IP address banned"))
)]
#[post("/instances/{id}/ip-bans")]
pub async fn ban_ip(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<IpBanRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::PLAYERS_MANAGE).await?;
	let body = body.into_inner();
	state.instances.ban_ip(id, &body.ip, ban_options(body.reason, body.duration_secs)).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::PlayersManage).target(body.ip.trim()).details("IP address banned"));
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/ip-bans/pardon",
	tag = "instances",
	request_body = IpPardonRequest,
	responses((status = 204, description = "IP address pardoned"))
)]
#[post("/instances/{id}/ip-bans/pardon")]
pub async fn pardon_ip(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<IpPardonRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::PLAYERS_MANAGE).await?;
	state.instances.pardon_ip(id, &body.ip).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::PlayersManage).target(body.ip.trim()).details("IP address unbanned"));
	Ok(HttpResponse::NoContent().finish())
}

fn describe(action: PlayerAction) -> &'static str {
	match action {
		PlayerAction::Op => "Made an operator",
		PlayerAction::Deop => "No longer an operator",
		PlayerAction::Whitelist => "Added to the whitelist",
		PlayerAction::Unwhitelist => "Removed from the whitelist",
		PlayerAction::Kick => "Kicked",
		PlayerAction::Ban => "Banned",
		PlayerAction::Pardon => "Unbanned",
	}
}
