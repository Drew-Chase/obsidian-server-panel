use actix_web::{get, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_instances::file_search::{self, SearchOptions};
use serde::{Deserialize, Serialize};
use tokio::fs;
use utoipa::{IntoParams, ToSchema};

use super::util::{authorize, blocking, io_err, resolve};
use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::state::AppState;

const MAX_QUERY_CHARS: usize = 200;
const DEFAULT_LIMIT: usize = 200;
const MAX_LIMIT: usize = 500;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
	/// Folder to search, relative to the instance root. Empty or `/` is the root.
	#[serde(default)]
	pub path: String,
	/// Text to find. Matching ignores case.
	pub q: String,
	/// Also search inside subfolders.
	#[serde(default)]
	pub subfolders: bool,
	/// Also search inside the text of files.
	#[serde(default)]
	pub contents: bool,
	/// Most matches to return. Defaults to 200 and is capped at 500.
	pub limit: Option<usize>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FileMatch {
	/// Path relative to the instance root.
	pub path: String,
	pub name: String,
	pub is_dir: bool,
	/// One-based line number, set for matches inside file contents.
	pub line: Option<u32>,
	/// The matching line, trimmed around the match.
	pub snippet: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FileSearchResult {
	pub matches: Vec<FileMatch>,
	/// True when a limit or time budget stopped the search early.
	pub truncated: bool,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/files/search",
	tag = "files",
	params(("id" = i64, Path, description = "Instance id"), SearchQuery),
	responses(
		(status = 200, description = "Matching names, and matching lines when contents are searched", body = FileSearchResult),
		(status = 400, description = "Empty or too long query, or the path is not a folder"),
		(status = 403, description = "Missing files.read"),
	)
)]
#[get("/search")]
pub async fn search_files(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<SearchQuery>,
) -> ApiResult<web::Json<FileSearchResult>> {
	let needle = query.q.trim();
	if needle.is_empty() || needle.chars().count() > MAX_QUERY_CHARS {
		return Err(CommonError::Invalid(format!("query must be 1 to {MAX_QUERY_CHARS} characters")).into());
	}
	let root = authorize(&state, &user, *id, Permission::FILES_READ).await?;
	let dir = resolve(&root, &query.path).await?;
	if !fs::metadata(&dir).await.map_err(io_err)?.is_dir() {
		return Err(CommonError::Invalid("path is not a folder".into()).into());
	}
	let options = SearchOptions {
		subfolders: query.subfolders,
		contents: query.contents,
		limit: query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT),
	};
	let needle = needle.to_owned();
	let outcome = blocking(move || file_search::search(&root, &dir, &needle, options)).await?;
	Ok(web::Json(FileSearchResult {
		matches: outcome
			.hits
			.into_iter()
			.map(|hit| FileMatch {
				path: hit.path,
				name: hit.name,
				is_dir: hit.is_dir,
				line: hit.line,
				snippet: hit.snippet,
			})
			.collect(),
		truncated: outcome.truncated,
	}))
}
