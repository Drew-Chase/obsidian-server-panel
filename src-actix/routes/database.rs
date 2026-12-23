use actix_files::NamedFile;
use actix_web::http::header::{ContentDisposition, DispositionParam, DispositionType};
use actix_web::{HttpRequest, HttpResponse, delete, get, post, web};
use chrono::{DateTime, Utc};
use obsidian_common::CommonError;
use obsidian_db::{CopyKind, DatabaseCopy};
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::{AdminUser, Credential, credential};
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct DatabaseCopyView {
	pub name: String,
	/// `daily`, `manual`, `before-update` or `before-restore`.
	#[schema(value_type = String)]
	pub kind: CopyKind,
	pub created_at: DateTime<Utc>,
	pub size: u64,
}

impl From<DatabaseCopy> for DatabaseCopyView {
	fn from(copy: DatabaseCopy) -> Self {
		Self { name: copy.name, kind: copy.kind, created_at: copy.created_at, size: copy.size }
	}
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DatabaseView {
	pub copies: Vec<DatabaseCopyView>,
	/// A copy replaces the database the next time the panel starts.
	pub restore_pending: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RestoreResponse {
	/// False when the panel has to be restarted by hand.
	pub restarting: bool,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(get_database)
		.service(create_copy)
		.service(download_copy)
		.service(restore_copy)
		.service(cancel_restore);
}

/// The copies hold every account's password hash, and restoring one changes who can sign in.
fn require_session(req: &HttpRequest) -> ApiResult<()> {
	match credential(req) {
		Some(Credential::Session(_)) => Ok(()),
		_ => Err(CommonError::Forbidden("sign in to the panel to do this; API tokens can't".into()).into()),
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/database",
	tag = "system",
	responses((status = 200, description = "Copies of the panel database, newest first", body = DatabaseView))
)]
#[get("/database")]
pub async fn get_database(_admin: AdminUser, state: web::Data<AppState>) -> ApiResult<web::Json<DatabaseView>> {
	let copies = state.db.copies();
	Ok(web::Json(DatabaseView {
		copies: copies.list()?.into_iter().map(Into::into).collect(),
		restore_pending: copies.staged().is_some(),
	}))
}

#[utoipa::path(
	post,
	path = "/api/v1/database/copies",
	tag = "system",
	responses((status = 201, description = "A copy of the database as it is now", body = DatabaseCopyView))
)]
#[post("/database/copies")]
pub async fn create_copy(_admin: AdminUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	let copy = state.db.create_copy(CopyKind::Manual).await?;
	Ok(HttpResponse::Created().json(DatabaseCopyView::from(copy)))
}

#[utoipa::path(
	get,
	path = "/api/v1/database/copies/{name}",
	tag = "system",
	params(("name" = String, Path, description = "Copy name")),
	responses(
		(status = 200, description = "The SQLite file", content_type = "application/octet-stream"),
		(status = 403, description = "Requires an administrator's browser session; API tokens are refused"),
		(status = 404, description = "Copy not found"),
	)
)]
#[get("/database/copies/{name}")]
pub async fn download_copy(
	admin: AdminUser,
	state: web::Data<AppState>,
	req: HttpRequest,
	name: web::Path<String>,
) -> ApiResult<HttpResponse> {
	require_session(&req)?;
	let file = NamedFile::open(state.db.copies().path(&name)?).map_err(CommonError::from)?;
	tracing::info!(user = admin.id, copy = %name, "database copy downloaded");
	let disposition = ContentDisposition {
		disposition: DispositionType::Attachment,
		parameters: vec![DispositionParam::Filename(format!("obsidian-{name}"))],
	};
	Ok(file.set_content_disposition(disposition).into_response(&req))
}

#[utoipa::path(
	post,
	path = "/api/v1/database/copies/{name}/restore",
	tag = "system",
	params(("name" = String, Path, description = "Copy name")),
	responses(
		(status = 202, description = "The copy replaces the database when the panel starts again", body = RestoreResponse),
		(status = 400, description = "The copy is damaged"),
		(status = 403, description = "Requires an administrator's browser session; API tokens are refused"),
		(status = 404, description = "Copy not found"),
	)
)]
#[post("/database/copies/{name}/restore")]
pub async fn restore_copy(
	admin: AdminUser,
	state: web::Data<AppState>,
	req: HttpRequest,
	name: web::Path<String>,
) -> ApiResult<HttpResponse> {
	require_session(&req)?;
	let copies = state.db.copies();
	copies.stage(&copies.path(&name)?).await?;
	tracing::warn!(user = admin.id, copy = %name, "database restore requested");
	Ok(HttpResponse::Accepted().json(RestoreResponse { restarting: restart(&state) }))
}

#[utoipa::path(
	delete,
	path = "/api/v1/database/restore",
	tag = "system",
	responses((status = 204, description = "The database stays as it is"))
)]
#[delete("/database/restore")]
pub async fn cancel_restore(_admin: AdminUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	state.db.copies().unstage()?;
	Ok(HttpResponse::NoContent().finish())
}

#[cfg(feature = "updater")]
fn restart(state: &AppState) -> bool {
	crate::updates::restart_soon(state.db.clone());
	true
}

#[cfg(not(feature = "updater"))]
fn restart(_state: &AppState) -> bool {
	false
}
