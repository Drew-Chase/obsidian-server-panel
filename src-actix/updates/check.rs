use std::time::Duration;

use color_eyre::Result;

use super::feed::Snapshot;
use super::{FEED, Method, check_enabled, method};
use crate::state::AppState;

pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
const FIRST_CHECK: Duration = Duration::from_secs(30);
const KIND: &str = "update";
const NOTIFIED_KEY: &str = "update_notified_version";

pub fn spawn(state: AppState) {
	tokio::spawn(async move {
		tokio::time::sleep(FIRST_CHECK).await;
		let mut ticker = tokio::time::interval(CHECK_INTERVAL);
		loop {
			ticker.tick().await;
			if let Err(error) = check(&state).await {
				tracing::warn!("update check failed: {error:#}");
			}
		}
	});
}

async fn check(state: &AppState) -> Result<()> {
	if !check_enabled(state).await? {
		return Ok(());
	}
	let snapshot = FEED.refresh(Duration::ZERO).await?;
	let notified = state.auth.setting(NOTIFIED_KEY).await?;
	let Some(notice) = notice(&snapshot, method(state.instances.is_hosted()), notified.as_deref()) else {
		return Ok(());
	};
	tracing::info!(current = %FEED.current_version(), latest = notice.version, "update available");
	state.auth.notify_admins(KIND, &notice.title, &notice.body).await?;
	state.auth.set_setting(NOTIFIED_KEY, &notice.version).await?;
	Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
	pub version: String,
	pub title: String,
	pub body: String,
}

/// The notification for a version administrators have not been told about. A hosted panel is updated for them.
pub fn notice(snapshot: &Snapshot, method: Method, notified: Option<&str>) -> Option<Notice> {
	let latest = snapshot.latest().filter(|release| release.newer)?;
	if method == Method::Managed || notified == Some(latest.version.as_str()) {
		return None;
	}
	Some(Notice {
		version: latest.version.clone(),
		title: format!("Obsidian {} is available", latest.version),
		body: "The changelog, behind the version number in the side bar, lists what changed and how to update.".to_owned(),
	})
}
