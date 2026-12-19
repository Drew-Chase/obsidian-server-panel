use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::disk::{DiskSpace, reserve, space, volume_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiskLevel {
	Ok,
	/// Below the threshold the administrator set.
	Low,
	/// Below the reserve, where new backups, uploads and installs are refused.
	Critical,
}

#[derive(Debug, Clone)]
pub struct Volume {
	pub id: String,
	pub space: DiskSpace,
	pub reserve: u64,
	pub level: DiskLevel,
	/// What the panel keeps on this volume, such as `instances` or `backups`.
	pub holds: Vec<&'static str>,
	pub path: PathBuf,
}

pub fn level(space: DiskSpace, warn_bytes: u64) -> DiskLevel {
	if space.available < reserve(space.total) {
		DiskLevel::Critical
	} else if space.available < warn_bytes {
		DiskLevel::Low
	} else {
		DiskLevel::Ok
	}
}

/// Groups the panel's folders by the volume they live on, so a disk shared by several folders is reported once.
/// A folder whose volume cannot be measured is left out.
pub fn volumes(locations: &[(&'static str, PathBuf)], warn_bytes: u64) -> Vec<Volume> {
	let mut found: Vec<Volume> = Vec::new();
	for (name, path) in locations {
		let id = volume_id(path);
		if let Some(volume) = found.iter_mut().find(|volume| volume.id == id) {
			volume.holds.push(name);
			continue;
		}
		let Ok(space) = space(path) else { continue };
		found.push(Volume {
			id,
			space,
			reserve: reserve(space.total),
			level: level(space, warn_bytes),
			holds: vec![name],
			path: path.clone(),
		});
	}
	found
}

/// Remembers which volumes were already reported, so an administrator hears about a full disk once and not every minute.
#[derive(Debug, Default)]
pub struct Alerts {
	reported: HashMap<String, (DiskLevel, Instant)>,
}

impl Alerts {
	/// True when `level` is worse than the last report for the volume, or the same one has gone unfixed for `repeat`.
	pub fn due(&mut self, volume: &str, level: DiskLevel, now: Instant, repeat: Duration) -> bool {
		if level == DiskLevel::Ok {
			self.reported.remove(volume);
			return false;
		}
		let due = match self.reported.get(volume) {
			None => true,
			Some((previous, at)) => level > *previous || now.duration_since(*at) >= repeat,
		};
		if due {
			self.reported.insert(volume.to_owned(), (level, now));
		}
		due
	}

	/// Drops volumes that are no longer monitored, for example after the backup folder moved.
	pub fn retain(&mut self, volumes: &[Volume]) {
		self.reported.retain(|id, _| volumes.iter().any(|volume| &volume.id == id));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const GIB: u64 = 1024 * 1024 * 1024;

	fn space(available: u64) -> DiskSpace {
		DiskSpace { total: 100 * GIB, available }
	}

	#[test]
	fn levels_follow_the_threshold_and_the_reserve() {
		assert_eq!(level(space(50 * GIB), 5 * GIB), DiskLevel::Ok);
		assert_eq!(level(space(4 * GIB), 5 * GIB), DiskLevel::Low);
		assert_eq!(level(space(GIB), 5 * GIB), DiskLevel::Critical);
	}

	#[test]
	fn a_zero_threshold_never_warns_but_the_reserve_still_counts() {
		assert_eq!(level(space(4 * GIB), 0), DiskLevel::Ok);
		assert_eq!(level(space(GIB), 0), DiskLevel::Critical);
	}

	#[test]
	fn folders_on_one_disk_are_reported_once() {
		let dir = tempfile::tempdir().unwrap();
		let locations = [("data", dir.path().to_path_buf()), ("backups", dir.path().join("backups"))];
		let found = volumes(&locations, 0);
		assert_eq!(found.len(), 1);
		assert_eq!(found[0].holds, ["data", "backups"]);
	}

	#[test]
	fn alerts_repeat_only_when_worse_or_overdue() {
		let mut alerts = Alerts::default();
		let day = Duration::from_secs(86_400);
		let start = Instant::now();
		assert!(alerts.due("a", DiskLevel::Low, start, day));
		assert!(!alerts.due("a", DiskLevel::Low, start + Duration::from_secs(60), day));
		assert!(alerts.due("a", DiskLevel::Critical, start + Duration::from_secs(120), day));
		assert!(!alerts.due("a", DiskLevel::Low, start + Duration::from_secs(180), day));
		assert!(alerts.due("a", DiskLevel::Low, start + day + Duration::from_secs(200), day));
	}

	#[test]
	fn a_recovered_volume_alerts_again_when_it_fills_up_later() {
		let mut alerts = Alerts::default();
		let day = Duration::from_secs(86_400);
		let start = Instant::now();
		assert!(alerts.due("a", DiskLevel::Low, start, day));
		assert!(!alerts.due("a", DiskLevel::Ok, start + Duration::from_secs(60), day));
		assert!(alerts.due("a", DiskLevel::Low, start + Duration::from_secs(120), day));
	}
}
