use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use actix_web::{HttpResponse, post, web};
use color_eyre::Result;
use obsidian_common::CommonError;
use obsidian_db::Db;
use self_update::ReleaseStatus;
use self_update::backends::github::Update;
use serde::Serialize;
use utoipa::ToSchema;

use super::CURRENT_VERSION;
use crate::auth::AdminUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const OWNER: &str = "Drew-Chase";
const REPO: &str = "obsidian-server-panel";
const BIN_NAME: &str = "obsidian";
const RESTART_DELAY: Duration = Duration::from_secs(1);
const ARCHIVE_PREFIX: &str = if cfg!(all(target_os = "linux", feature = "tray")) {
	"obsidian-desktop-"
} else {
	"obsidian-"
};
const ARCHIVE_EXTENSION: &str = if cfg!(windows) { ".zip" } else { ".tar.gz" };

static APPLYING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct ApplyResponse {
	pub updated: bool,
	pub version: Option<String>,
	pub restarting: bool,
}

fn updater() -> Result<Update> {
	let archive = format!("{ARCHIVE_PREFIX}{}{ARCHIVE_EXTENSION}", self_update::get_target());
	Ok(Update::configure()
		.repo_owner(OWNER)
		.repo_name(REPO)
		.bin_name(BIN_NAME)
		.asset_identifier(archive)
		.current_version(CURRENT_VERSION)
		.show_download_progress(false)
		.show_output(false)
		.no_confirm(true)
		.build()?)
}

fn apply() -> Result<Option<String>> {
	Ok(match updater()?.update_extended()? {
		ReleaseStatus::Updated(release) => Some(release.version().to_owned()),
		_ => None,
	})
}

fn internal(error: color_eyre::Report) -> ApiError {
	CommonError::Other(format!("{error:#}")).into()
}

/// Restarts in place once the current response had time to leave.
pub fn restart_soon(db: Db) {
	tokio::spawn(async move {
		tokio::time::sleep(RESTART_DELAY).await;
		match db.flush().await {
			Ok(()) => restart(),
			Err(error) => {
				APPLYING.store(false, Ordering::Release);
				tracing::error!(%error, "database flush failed, skipping the restart");
			}
		}
	});
}

fn restart() {
	if crate::service::is_windows_service() {
		std::process::exit(1);
	}
	let Err(error) = self_update::restart::restart();
	APPLYING.store(false, Ordering::Release);
	tracing::error!(%error, "failed to restart");
}

#[utoipa::path(
	post,
	path = "/api/v1/updates/apply",
	tag = "system",
	responses(
		(status = 200, description = "Update result; the panel restarts when updated", body = ApplyResponse),
		(status = 409, description = "An update is already being applied")
	)
)]
#[post("/updates/apply")]
pub async fn apply_update(
	_admin: AdminUser,
	state: web::Data<AppState>,
) -> ApiResult<HttpResponse> {
	if APPLYING.swap(true, Ordering::AcqRel) {
		return Err(CommonError::Conflict("an update is already being applied".into()).into());
	}
	let version = match tokio::task::spawn_blocking(apply).await.map_err(color_eyre::Report::from).flatten() {
		Ok(Some(version)) => version,
		other => {
			APPLYING.store(false, Ordering::Release);
			other.map_err(internal)?;
			return Ok(HttpResponse::Ok().json(ApplyResponse::default()));
		}
	};
	restart_soon(state.db.clone());
	Ok(HttpResponse::Ok().json(ApplyResponse {
		updated: true,
		version: Some(version),
		restarting: true,
	}))
}

#[derive(utoipa::OpenApi)]
#[openapi(paths(apply_update), components(schemas(ApplyResponse)))]
pub struct InstallApi;
