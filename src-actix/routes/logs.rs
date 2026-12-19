use actix_web::{get, post, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_instances::logbook::{
	self as logs, DEFAULT_PAGE_LINES, LogAnalysis, LogFile, LogLevel, LogPage, LogSearchResult, SharePreview, SharedLog, ViewOptions,
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const DEFAULT_SEARCH_HITS: usize = 200;
const MAX_SEARCH_HITS: usize = 500;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LogPath {
	/// Path of the log file relative to the instance root, as listed by the logs endpoint.
	pub path: String,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ViewQuery {
	/// Path of the log file relative to the instance root.
	pub path: String,
	/// Only lines containing this text, ignoring case.
	pub q: Option<String>,
	/// Treat `q` as a regular expression.
	#[serde(default)]
	pub regex: bool,
	/// Only entries at this level or above. Stack traces follow the entry they belong to.
	pub level: Option<LogLevel>,
	/// Index among the matching lines. Omitted returns the last page.
	pub offset: Option<usize>,
	/// Lines per page. Defaults to 500 and is capped at 2000.
	pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
	/// Text to find in every log and crash report, ignoring case.
	pub q: String,
	#[serde(default)]
	pub regex: bool,
	/// Most matches to return. Defaults to 200 and is capped at 500.
	pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ShareRequest {
	pub path: String,
	/// Must be true. The log leaves the panel only after the person has seen the preview and agreed.
	pub confirmed: bool,
}

fn log_file(state: &AppState, id: InstanceId, path: &str) -> ApiResult<(std::path::PathBuf, logs::LogKind)> {
	Ok(logs::resolve(&state.paths.instance_dir(id), path)?)
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/logs",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "Logs and crash reports, newest first", body = [LogFile]),
		(status = 403, description = "Missing console.read"),
	)
)]
#[get("")]
pub async fn list_logs(state: web::Data<AppState>, user: AuthUser, id: web::Path<InstanceId>) -> ApiResult<web::Json<Vec<LogFile>>> {
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let root = state.paths.instance_dir(*id);
	Ok(web::Json(super::files::util::blocking(move || Ok(logs::list(&root))).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/logs/view",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id"), ViewQuery),
	responses(
		(status = 200, description = "A page of lines, filtered by text and level", body = LogPage),
		(status = 400, description = "Not a log file, or an invalid pattern"),
		(status = 403, description = "Missing console.read"),
		(status = 404, description = "The file does not exist"),
	)
)]
#[get("/view")]
pub async fn view_log(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<ViewQuery>,
) -> ApiResult<web::Json<LogPage>> {
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let (path, _) = log_file(&state, *id, &query.path)?;
	let query = query.into_inner();
	let options = ViewOptions {
		text: query.q,
		regex: query.regex,
		min_level: query.level,
		offset: query.offset,
		limit: query.limit.unwrap_or(DEFAULT_PAGE_LINES),
	};
	Ok(web::Json(super::files::util::blocking(move || logs::view(&path, &options)).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/logs/search",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id"), SearchQuery),
	responses(
		(status = 200, description = "Matching lines across every log and crash report", body = LogSearchResult),
		(status = 400, description = "Empty or too long query, or an invalid pattern"),
		(status = 403, description = "Missing console.read"),
	)
)]
#[get("/search")]
pub async fn search_logs(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<SearchQuery>,
) -> ApiResult<web::Json<LogSearchResult>> {
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let root = state.paths.instance_dir(*id);
	let query = query.into_inner();
	let limit = query.limit.unwrap_or(DEFAULT_SEARCH_HITS).clamp(1, MAX_SEARCH_HITS);
	let result = super::files::util::blocking(move || {
		let files = logs::list(&root);
		logs::search(&root, &files, &query.q, query.regex, limit)
	})
	.await?;
	Ok(web::Json(result))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/logs/analysis",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id"), LogPath),
	responses(
		(status = 200, description = "Plain-language hints for what went wrong", body = LogAnalysis),
		(status = 403, description = "Missing console.read"),
		(status = 404, description = "The file does not exist"),
	)
)]
#[get("/analysis")]
pub async fn analyze_log(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<LogPath>,
) -> ApiResult<web::Json<LogAnalysis>> {
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let (path, kind) = log_file(&state, *id, &query.path)?;
	Ok(web::Json(super::files::util::blocking(move || logs::analyze(&path, kind)).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/logs/share/preview",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id"), LogPath),
	responses(
		(status = 200, description = "What would be uploaded and what was removed from it. Nothing is uploaded.", body = SharePreview),
		(status = 403, description = "Missing console.read"),
		(status = 404, description = "The file does not exist"),
	)
)]
#[get("/share/preview")]
pub async fn share_preview(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<LogPath>,
) -> ApiResult<web::Json<SharePreview>> {
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let (path, _) = log_file(&state, *id, &query.path)?;
	let prepared = super::files::util::blocking(move || logs::prepare_share(&path)).await?;
	Ok(web::Json(prepared.preview()))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/logs/share",
	tag = "logs",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ShareRequest,
	responses(
		(status = 200, description = "The log was uploaded to mclo.gs with IP addresses, emails and secrets removed", body = SharedLog),
		(status = 400, description = "Not confirmed, or not a log file"),
		(status = 403, description = "Missing console.read"),
		(status = 502, description = "mclo.gs could not be reached or refused the log"),
	)
)]
#[post("/share")]
pub async fn share_log(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	body: web::Json<ShareRequest>,
) -> ApiResult<web::Json<SharedLog>> {
	if !body.confirmed {
		return Err(CommonError::Invalid("confirm the upload after reviewing the preview".into()).into());
	}
	require_instance_perm(&state, &user, *id, Permission::CONSOLE_READ).await?;
	let (path, _) = log_file(&state, *id, &body.path)?;
	let prepared = super::files::util::blocking(move || logs::prepare_share(&path)).await?;
	let shared = logs::upload_share(prepared.text).await.map_err(|error| ApiError::BadGateway(error.0))?;
	tracing::info!(instance = *id, user = user.id, url = %shared.url, "shared a log to mclo.gs");
	Ok(web::Json(shared))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::scope("/instances/{id}/logs")
			.service(list_logs)
			.service(view_log)
			.service(search_logs)
			.service(analyze_log)
			.service(share_preview)
			.service(share_log),
	);
}
