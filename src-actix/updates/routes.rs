use std::sync::Arc;
use std::time::Duration;

use actix_web::{HttpResponse, get, web};
use chrono::{DateTime, Utc};
use obsidian_common::CommonError;
use semver::Version;
use serde::{Deserialize, Serialize};
use utoipa::{OpenApi, ToSchema};

use super::check::CHECK_INTERVAL;
use super::feed::Snapshot;
use super::releases::{Release, parse_version};
use super::{FEED, Method, check_enabled, method};
use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const REFRESH_FLOOR: Duration = Duration::from_secs(60);
const DEFAULT_PAGE: usize = 10;
const MAX_PAGE: usize = 50;

#[derive(Debug, Serialize, ToSchema)]
pub struct UpdateStatus {
	pub current_version: String,
	/// The newest published release, or `None` when none is known yet.
	pub latest_version: Option<String>,
	pub update_available: bool,
	/// When GitHub last answered, or `None` when it has not been asked or could not be reached.
	pub checked_at: Option<DateTime<Utc>>,
	pub method: Method,
	/// False when the `update_check` setting or `OBSIDIAN_UPDATE_CHECK` turns the check off.
	pub check_enabled: bool,
}

#[derive(Debug, Deserialize)]
struct UpdateQuery {
	#[serde(default)]
	refresh: bool,
}

#[derive(Debug, Deserialize)]
struct ReleaseQuery {
	before: Option<String>,
	limit: Option<usize>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReleasePage<'a> {
	/// Newest version first.
	pub releases: &'a [Release],
	/// Older releases follow; ask again with `before` set to the last version here.
	pub has_more: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VersionEntry<'a> {
	pub version: &'a str,
	pub published_at: Option<DateTime<Utc>>,
	/// Newer than the running panel.
	pub newer: bool,
	/// The version the panel runs.
	pub current: bool,
}

fn status(snapshot: Option<&Snapshot>, method: Method, check_enabled: bool) -> UpdateStatus {
	UpdateStatus {
		current_version: FEED.current_version().to_string(),
		latest_version: snapshot.and_then(Snapshot::latest).map(|release| release.version.clone()),
		update_available: snapshot.is_some_and(Snapshot::update_available),
		checked_at: snapshot.map(|snapshot| snapshot.checked_at),
		method,
		check_enabled,
	}
}

fn unreachable(error: color_eyre::Report) -> ApiError {
	ApiError::Upstream(format!("GitHub could not be asked for releases: {error:#}"))
}

/// The list the changelog shows. While checks are off it is whatever an earlier check left, without asking GitHub.
async fn releases(state: &AppState) -> ApiResult<Option<Arc<Snapshot>>> {
	if !check_enabled(state).await? {
		return Ok(FEED.snapshot());
	}
	FEED.current(CHECK_INTERVAL).await.map(Some).map_err(unreachable)
}

pub fn page<'a>(releases: &'a [Release], before: Option<&Version>, limit: usize) -> ReleasePage<'a> {
	let start = before.map_or(0, |before| releases.partition_point(|release| release.number >= *before));
	let end = releases.len().min(start + limit.clamp(1, MAX_PAGE));
	ReleasePage { releases: &releases[start..end], has_more: end < releases.len() }
}

#[utoipa::path(
	get,
	path = "/api/v1/updates",
	tag = "system",
	params(("refresh" = Option<bool>, Query, description = "Ask GitHub now instead of using the last check. Administrators only, at most once a minute")),
	responses(
		(status = 200, description = "The running version and the newest release", body = UpdateStatus),
		(status = 424, description = "A forced check could not reach GitHub")
	)
)]
#[get("/updates")]
pub async fn get_updates(user: AuthUser, state: web::Data<AppState>, web::Query(query): web::Query<UpdateQuery>) -> ApiResult<HttpResponse> {
	let method = method(state.instances.is_hosted());
	let enabled = check_enabled(&state).await?;
	let snapshot = match (enabled, query.refresh && user.is_admin) {
		(false, _) => None,
		(true, true) => Some(FEED.refresh(REFRESH_FLOOR).await.map_err(unreachable)?),
		(true, false) => FEED.current(CHECK_INTERVAL).await.ok(),
	};
	Ok(HttpResponse::Ok().json(status(snapshot.as_deref(), method, enabled)))
}

#[utoipa::path(
	get,
	path = "/api/v1/updates/releases",
	tag = "system",
	params(
		("before" = Option<String>, Query, description = "Only releases older than this version"),
		("limit" = Option<usize>, Query, description = "How many releases to return, 10 by default and 50 at most")
	),
	responses(
		(status = 200, description = "Release notes, newest version first", body = ReleasePage),
		(status = 400, description = "`before` is not a version"),
		(status = 424, description = "GitHub could not be reached and no earlier list is kept")
	)
)]
#[get("/updates/releases")]
pub async fn list_releases(_user: AuthUser, state: web::Data<AppState>, web::Query(query): web::Query<ReleaseQuery>) -> ApiResult<HttpResponse> {
	let before = match query.before.as_deref() {
		Some(text) => Some(parse_version(text).ok_or_else(|| CommonError::Invalid(format!("{text} is not a version")))?),
		None => None,
	};
	let snapshot = releases(&state).await?;
	let all = snapshot.as_ref().map_or(&[][..], |snapshot| &snapshot.releases);
	Ok(HttpResponse::Ok().json(page(all, before.as_ref(), query.limit.unwrap_or(DEFAULT_PAGE))))
}

#[utoipa::path(
	get,
	path = "/api/v1/updates/versions",
	tag = "system",
	responses(
		(status = 200, description = "Every released version, newest first", body = [VersionEntry]),
		(status = 424, description = "GitHub could not be reached and no earlier list is kept")
	)
)]
#[get("/updates/versions")]
pub async fn list_versions(_user: AuthUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	let snapshot = releases(&state).await?;
	let all = snapshot.as_ref().map_or(&[][..], |snapshot| &snapshot.releases);
	let versions: Vec<VersionEntry> = all
		.iter()
		.map(|release| VersionEntry {
			version: &release.version,
			published_at: release.published_at,
			newer: release.newer,
			current: release.number == *FEED.current_version(),
		})
		.collect();
	Ok(HttpResponse::Ok().json(versions))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(get_updates).service(list_releases).service(list_versions);
	#[cfg(feature = "updater")]
	cfg.service(super::install::apply_update);
}

#[derive(OpenApi)]
#[openapi(paths(get_updates, list_releases, list_versions), components(schemas(UpdateStatus, ReleasePage, VersionEntry, Release, Method)))]
struct UpdatesApi;

pub fn openapi() -> utoipa::openapi::OpenApi {
	#[cfg_attr(not(feature = "updater"), expect(unused_mut))]
	let mut doc = UpdatesApi::openapi();
	#[cfg(feature = "updater")]
	doc.merge(super::install::InstallApi::openapi());
	doc
}
