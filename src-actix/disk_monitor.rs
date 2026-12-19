use std::path::PathBuf;
use std::time::{Duration, Instant};

use bytesize::ByteSize;
use obsidian_common::{Alerts, DiskLevel, Volume, volumes};
use tokio::task::JoinHandle;

use crate::error::ApiResult;
use crate::routes::settings::disk_warn_gb;
use crate::state::AppState;

const KIND: &str = "disk";
const FIRST_CHECK: Duration = Duration::from_secs(15);
const CHECK_EVERY: Duration = Duration::from_secs(60);
const REMIND_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const GIB: u64 = 1024 * 1024 * 1024;

pub fn locations(state: &AppState) -> Vec<(&'static str, PathBuf)> {
	vec![
		("data", state.paths.data_dir.clone()),
		("instances", state.paths.instances_dir.clone()),
		("backups", state.backups.location()),
	]
}

pub async fn measure(state: &AppState) -> ApiResult<Vec<Volume>> {
	let warn_bytes = disk_warn_gb(state).await?.saturating_mul(GIB);
	let locations = locations(state);
	Ok(tokio::task::spawn_blocking(move || volumes(&locations, warn_bytes)).await.unwrap_or_default())
}

pub fn spawn(state: AppState) -> JoinHandle<()> {
	tokio::spawn(async move {
		let mut alerts = Alerts::default();
		tokio::time::sleep(FIRST_CHECK).await;
		let mut ticker = tokio::time::interval(CHECK_EVERY);
		loop {
			ticker.tick().await;
			if let Err(error) = check(&state, &mut alerts).await {
				tracing::warn!(%error, "could not check the free disk space");
			}
		}
	})
}

async fn check(state: &AppState, alerts: &mut Alerts) -> ApiResult<()> {
	let found = measure(state).await?;
	alerts.retain(&found);
	let enabled = disk_warn_gb(state).await? > 0;
	for volume in &found {
		let level = if enabled { volume.level } else { DiskLevel::Ok };
		if alerts.due(&volume.id, level, Instant::now(), REMIND_EVERY) {
			let (title, body) = message(volume);
			state.auth.notify_admins(KIND, title, &body).await?;
		}
	}
	Ok(())
}

fn message(volume: &Volume) -> (&'static str, String) {
	let free = ByteSize(volume.space.available);
	let total = ByteSize(volume.space.total);
	let holds = volume.holds.join(", ");
	if volume.level == DiskLevel::Critical {
		let body = format!(
			"Only {free} of {total} is free on the disk that holds {holds}. New backups, uploads and installs are refused until space is freed."
		);
		return ("Disk space is critically low", body);
	}
	("Disk space is running low", format!("{free} of {total} is free on the disk that holds {holds}."))
}

#[cfg(test)]
mod tests {
	use obsidian_common::DiskSpace;

	use super::*;

	fn volume(level: DiskLevel) -> Volume {
		Volume {
			id: "1".into(),
			space: DiskSpace { total: 100 * GIB, available: 3 * GIB },
			reserve: 2 * GIB,
			level,
			holds: vec!["instances", "backups"],
			path: PathBuf::from("/srv"),
		}
	}

	#[test]
	fn a_warning_names_what_the_disk_holds() {
		let (title, body) = message(&volume(DiskLevel::Low));
		assert_eq!(title, "Disk space is running low");
		assert!(body.contains("instances, backups"));
		assert!(body.contains("3.0 GiB"));
	}

	#[test]
	fn a_critical_disk_says_jobs_are_refused() {
		let (title, body) = message(&volume(DiskLevel::Critical));
		assert_eq!(title, "Disk space is critically low");
		assert!(body.contains("refused"));
	}
}
