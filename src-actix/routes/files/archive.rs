use std::path::{Path, PathBuf};

use actix_files::NamedFile;
use actix_web::http::header::ContentDisposition;
use actix_web::{HttpRequest, HttpResponse, get, post, web};
use obsidian_activity::Action;
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_instances::{is_server_properties, redact_server_properties_text};
use serde::{Deserialize, Serialize};
use tokio::fs;
use utoipa::{IntoParams, ToSchema};

use super::browse::PathQuery;
use super::compress::{self, ArchiveJob, Reservation};
use super::extract::{self, ArchiveKind, ExtractJob};
use super::stored_zip;
use super::util::{authorize, blocking, display_path, invalid, io_err, parent_path, record_change, resolve};
use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::routes::streaming;
use crate::state::AppState;

const MAX_SELECTION: usize = 512;

#[derive(Debug, Deserialize, ToSchema)]
pub struct ArchiveRequest {
	/// Entries to include. Folders are added recursively. Each must be inside the folder the zip is written to.
	pub paths: Vec<String>,
	/// Destination `.zip` path. Must not exist yet.
	pub dest: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ArchiveStarted {
	pub task_id: u64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ExtractRequest {
	/// Archive to extract (`.zip`, `.tar.gz` or `.tgz`).
	pub path: String,
	/// Destination folder, created when missing. Defaults to the archive's folder.
	pub dest: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SelectionQuery {
	/// Folder that holds the selection. Entries in the zip are named relative to it.
	#[serde(default)]
	pub dir: String,
	/// JSON array of instance-relative paths. Each must be inside `dir`.
	pub paths: String,
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/files/archive",
	tag = "files",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ArchiveRequest,
	responses(
		(status = 202, description = "Zip started as a background task", body = ArchiveStarted),
		(status = 400, description = "Invalid entries or archive name"),
		(status = 404, description = "An entry does not exist"),
		(status = 409, description = "The destination exists or is already being written"),
	)
)]
#[post("/archive")]
pub async fn archive_entries(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	body: web::Json<ArchiveRequest>,
) -> ApiResult<HttpResponse> {
	let root = authorize(&state, &user, *id, Permission::FILES_READ | Permission::FILES_WRITE).await?;
	let ArchiveRequest { paths, dest: rel } = body.into_inner();
	if paths.is_empty() {
		return Err(CommonError::Invalid("nothing to compress".into()).into());
	}
	ensure_zip_name(&rel)?;
	let dest = resolve(&root, &rel).await?;
	let folder = dest.parent().unwrap_or(&root).to_path_buf();
	let mut sources = Vec::with_capacity(paths.len());
	for path in &paths {
		sources.push(resolve_inside(&root, path, &folder).await?);
	}
	let reservation = Reservation::claim(&dest)?;
	let name = file_name(&dest, "archive.zip");
	let task = state.tasks.create("file_archive", format!("Compress to {name}"), Some(user.id));
	let started = ArchiveStarted { task_id: task.id() };
	let details = format!("{} selected", paths.len());
	record_change(&state, &user, *id, Action::FilesArchive, &rel, &details);
	compress::spawn(task, ArchiveJob { rel, sources, folder, dest, reservation });
	Ok(HttpResponse::Accepted().json(started))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/files/extract",
	tag = "files",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = ExtractRequest,
	responses(
		(status = 202, description = "Extraction started as a background task. It finishes with the archive path, the destination and the number of entries", body = ArchiveStarted),
		(status = 400, description = "Invalid or unsupported archive"),
		(status = 404, description = "The archive does not exist"),
	)
)]
#[post("/extract")]
pub async fn extract_archive(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	body: web::Json<ExtractRequest>,
) -> ApiResult<HttpResponse> {
	let root = authorize(&state, &user, *id, Permission::FILES_READ | Permission::FILES_WRITE).await?;
	let ExtractRequest { path: rel, dest } = body.into_inner();
	let kind = ArchiveKind::detect(&rel)?;
	let archive = resolve(&root, &rel).await?;
	if !fs::metadata(&archive).await.map_err(io_err)?.is_file() {
		return Err(CommonError::Invalid("the archive must be a file".into()).into());
	}
	let dest_rel = dest.unwrap_or_else(|| parent_path(&rel));
	let dest_dir = resolve(&root, &dest_rel).await?;
	if fs::metadata(&dest_dir).await.is_ok_and(|metadata| !metadata.is_dir()) {
		return Err(CommonError::Invalid("the destination must be a folder".into()).into());
	}
	let name = file_name(&archive, "archive");
	let task = state.tasks.create("file_extract", format!("Extract {name}"), Some(user.id));
	let started = ArchiveStarted { task_id: task.id() };
	record_change(&state, &user, *id, Action::FilesExtract, &rel, &format!("Into {}", display_path(&dest_rel)));
	extract::spawn(task, ExtractJob { root, kind, archive, rel, dest_rel });
	Ok(HttpResponse::Accepted().json(started))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/files/download",
	tag = "files",
	params(("id" = i64, Path, description = "Instance id"), PathQuery),
	responses(
		(status = 200, description = "File contents, or a streamed zip of a folder", content_type = "application/octet-stream"),
		(status = 404, description = "Path does not exist"),
	)
)]
#[get("/download")]
pub async fn download(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<PathQuery>,
	req: HttpRequest,
) -> ApiResult<HttpResponse> {
	let root = authorize(&state, &user, *id, Permission::FILES_READ).await?;
	let path = resolve(&root, &query.path).await?;
	let metadata = fs::metadata(&path).await.map_err(io_err)?;
	if !metadata.is_dir() {
		let name = file_name(&path, "download");
		if is_server_properties(&path) {
			return redacted_download(&path, name).await;
		}
		let file = fs::File::open(&path).await.map_err(io_err)?.into_std().await;
		let named = NamedFile::from_file(file, &path).map_err(io_err)?;
		return Ok(named.set_content_disposition(ContentDisposition::attachment(name)).into_response(&req));
	}

	let name = format!("{}.zip", file_name(&path, "instance"));
	let folder = path.parent().unwrap_or(&root).to_path_buf();
	stream_zip(&name, vec![path], folder).await
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/files/zip",
	tag = "files",
	params(("id" = i64, Path, description = "Instance id"), SelectionQuery),
	responses(
		(status = 200, description = "Streamed zip of the selection", content_type = "application/zip"),
		(status = 400, description = "Invalid selection"),
		(status = 404, description = "An entry does not exist"),
	)
)]
#[get("/zip")]
pub async fn zip_selection(
	state: web::Data<AppState>,
	user: AuthUser,
	id: web::Path<InstanceId>,
	query: web::Query<SelectionQuery>,
) -> ApiResult<HttpResponse> {
	let root = authorize(&state, &user, *id, Permission::FILES_READ).await?;
	let relatives: Vec<String> = serde_json::from_str(&query.paths).map_err(invalid)?;
	if relatives.is_empty() || relatives.len() > MAX_SELECTION {
		return Err(CommonError::Invalid(format!("select between 1 and {MAX_SELECTION} entries")).into());
	}
	let dir = query.dir.trim_matches('/');
	let folder = resolve(&root, dir).await?;
	if !fs::metadata(&folder).await.map_err(io_err)?.is_dir() {
		return Err(CommonError::Invalid("the selection must be inside a folder".into()).into());
	}
	let mut sources = Vec::with_capacity(relatives.len());
	for relative in &relatives {
		sources.push(resolve_inside(&root, relative, &folder).await?);
	}
	stream_zip(&selection_name(dir), sources, folder).await
}

async fn redacted_download(path: &Path, name: String) -> ApiResult<HttpResponse> {
	let bytes = fs::read(path).await.map_err(io_err)?;
	let text = redact_server_properties_text(&String::from_utf8_lossy(&bytes));
	Ok(HttpResponse::Ok()
		.insert_header(ContentDisposition::attachment(name))
		.content_type("text/plain; charset=utf-8")
		.body(text))
}

fn file_name(path: &Path, fallback: &str) -> String {
	path.file_name().map_or_else(|| fallback.to_owned(), |name| name.to_string_lossy().into_owned())
}

fn ensure_zip_name(rel: &str) -> Result<()> {
	if rel.to_ascii_lowercase().ends_with(".zip") {
		Ok(())
	} else {
		Err(CommonError::Invalid("the archive name must end in .zip".into()))
	}
}

async fn resolve_inside(root: &Path, relative: &str, folder: &Path) -> ApiResult<PathBuf> {
	let path = resolve(root, relative).await?;
	if !path.starts_with(folder) {
		return Err(CommonError::Invalid(format!("`{relative}` is outside the folder of the archive")).into());
	}
	fs::symlink_metadata(&path).await.map_err(io_err)?;
	Ok(path)
}

fn selection_name(dir: &str) -> String {
	let folder = dir.rsplit('/').next().filter(|part| !part.is_empty()).unwrap_or("files");
	format!("{folder}.zip")
}

/// The tree is walked before responding, so a failing walk is an error response, not a truncated download.
pub(crate) async fn stream_zip(file_name: &str, sources: Vec<PathBuf>, folder: PathBuf) -> ApiResult<HttpResponse> {
	let plan = blocking(move || stored_zip::collect(&sources, &folder, &[])).await?;
	let (writer, body) = streaming::channel();
	tokio::task::spawn_blocking(move || {
		if let Err(error) = stored_zip::write_stream(writer, &plan.entries, |_, _| Ok(())) {
			tracing::warn!(%error, "zip download aborted");
		}
	});
	Ok(streaming::zip_response(file_name, body))
}

