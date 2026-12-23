mod check;
mod feed;
#[cfg(feature = "updater")]
mod install;
mod releases;
mod routes;
#[cfg(test)]
mod tests;

use std::sync::LazyLock;
use std::time::Duration;

use serde::Serialize;
use utoipa::ToSchema;

use crate::error::ApiResult;
use crate::state::AppState;
use feed::Feed;

pub use check::spawn;
#[cfg(feature = "updater")]
pub use install::restart_soon;
pub use routes::{configure, openapi};

pub const UPDATE_CHECK_KEY: &str = "update_check";
const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES_URL: &str = "https://api.github.com/repos/Drew-Chase/obsidian-server-panel/releases";
const USER_AGENT: &str = concat!("obsidian-server-panel/", env!("CARGO_PKG_VERSION"), " (+https://github.com/Drew-Chase/obsidian-server-panel)");
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

static FEED: LazyLock<Feed> = LazyLock::new(|| {
	let current = releases::parse_version(CURRENT_VERSION).expect("the package version is a semantic version");
	let client = reqwest::Client::builder()
		.user_agent(USER_AGENT)
		.connect_timeout(CONNECT_TIMEOUT)
		.timeout(REQUEST_TIMEOUT)
		.build()
		.expect("static http client configuration is valid");
	Feed::new(client, releases_url(), current)
});

/// How this build is updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Method {
	/// The panel downloads the release and restarts in place.
	Install,
	/// A new image is pulled and the container is created again.
	Docker,
	/// The hosting provider updates the panel.
	Managed,
	/// A build without the installer: the new release is downloaded by hand.
	Manual,
}

pub fn method(hosted: bool) -> Method {
	if hosted {
		Method::Managed
	} else if cfg!(feature = "docker") {
		Method::Docker
	} else if cfg!(feature = "updater") {
		Method::Install
	} else {
		Method::Manual
	}
}

/// Whether the panel may ask GitHub for releases: `OBSIDIAN_UPDATE_CHECK`, else the stored setting, else on.
pub async fn check_enabled(state: &AppState) -> ApiResult<bool> {
	if let Some(enabled) = state.config.update_check {
		return Ok(enabled);
	}
	Ok(state.auth.setting(UPDATE_CHECK_KEY).await?.as_deref() != Some("false"))
}

#[cfg(debug_assertions)]
fn releases_url() -> String {
	std::env::var("OBSIDIAN_DEV_RELEASES_URL").unwrap_or_else(|_| RELEASES_URL.to_owned())
}

#[cfg(not(debug_assertions))]
fn releases_url() -> String {
	RELEASES_URL.to_owned()
}
