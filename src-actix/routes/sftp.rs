use actix_web::{HttpResponse, get, web};
use serde::Serialize;
use utoipa::ToSchema;

use crate::auth::AuthUser;
use crate::error::ApiResult;
use crate::sftp_supervisor::{self, HOST_KEY_FILE};
use crate::state::AppState;

#[derive(Debug, Serialize, ToSchema)]
pub struct SftpConnection {
	/// `null` when SFTP is turned off.
	pub port: Option<u16>,
	pub running: bool,
	/// Host name from the panel's public URL, when one is set. Clients fall back to the address they reached the panel at.
	pub host: Option<String>,
	/// `SHA256:...` fingerprint of the server's host key, for checking the first connection.
	pub host_key_fingerprint: Option<String>,
}

#[utoipa::path(
	get,
	path = "/api/v1/sftp",
	tag = "files",
	responses((status = 200, description = "What an SFTP client needs to connect", body = SftpConnection))
)]
#[get("/sftp")]
pub async fn connection(state: web::Data<AppState>, _user: AuthUser) -> ApiResult<HttpResponse> {
	let port = (state.config.sftp_port != 0).then_some(state.config.sftp_port);
	let host_key_fingerprint = match port {
		Some(_) => obsidian_sftp::host_key_fingerprint(state.paths.data_dir.join(HOST_KEY_FILE)).await,
		None => None,
	};
	Ok(HttpResponse::Ok().json(SftpConnection {
		port,
		running: sftp_supervisor::is_running(),
		host: state.public_url.get().as_deref().and_then(host_of),
		host_key_fingerprint,
	}))
}

fn host_of(url: &str) -> Option<String> {
	url.parse::<actix_web::http::Uri>().ok()?.host().map(str::to_owned)
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(connection);
}
