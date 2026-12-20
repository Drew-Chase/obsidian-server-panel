use std::sync::LazyLock;

use actix_web::{HttpResponse, get, web};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

use crate::error::ApiResult;
use crate::state::AppState;

static STARTED_AT: LazyLock<DateTime<Utc>> = LazyLock::new(Utc::now);

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
	pub status: &'static str,
	pub version: &'static str,
	pub build: &'static str,
	pub setup_required: bool,
	pub smtp_enabled: bool,
	/// The page origin passkeys work on, or `None` when the public URL is not HTTPS on a domain name.
	pub passkey_origin: Option<String>,
	/// The single sign-on button label, or `None` while single sign-on is off or the panel has no public URL.
	pub sso_name: Option<String>,
	pub running_instances: usize,
	pub sftp_port: Option<u16>,
	pub sftp_running: bool,
	pub updater_enabled: bool,
	/// The panel runs in a hosting account, behind the host agent.
	pub hosted: bool,
	pub hosting: Option<crate::hosting::HostingInfo>,
	/// Whether new servers forward their port with UPnP unless the creator chooses. Always false when hosted.
	pub upnp_default: bool,
	/// Changes whenever the panel restarts.
	pub started_at: DateTime<Utc>,
}

#[utoipa::path(
	get,
	path = "/api/v1/health",
	tag = "system",
	responses((status = 200, description = "Panel health", body = HealthResponse))
)]
#[get("/health")]
pub async fn health(state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	Ok(HttpResponse::Ok().json(HealthResponse {
		status: "ok",
		version: env!("CARGO_PKG_VERSION"),
		build: env!("BUILD"),
		setup_required: state.auth.setup_required().await?,
		smtp_enabled: crate::email::effective_smtp(&state).await?.is_some(),
		passkey_origin: crate::routes::auth::passkey::relying_party(&state).ok().map(|rp| rp.origin().to_owned()),
		sso_name: match state.public_url.get() {
			Some(_) => state.auth.sso_button().await.unwrap_or_default(),
			None => None,
		},
		running_instances: state.instances.running_count(),
		sftp_port: (state.config.sftp_port != 0).then_some(state.config.sftp_port),
		sftp_running: crate::sftp_supervisor::is_running(),
		updater_enabled: cfg!(feature = "updater"),
		hosted: state.instances.is_hosted(),
		hosting: crate::hosting::info(&state),
		upnp_default: !state.instances.is_hosted() && state.instances.upnp_default().await?,
		started_at: *STARTED_AT,
	}))
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	LazyLock::force(&STARTED_AT);
	cfg.service(health);
}
