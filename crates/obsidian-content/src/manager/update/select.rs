use crate::model::{ProjectVersion, ReleaseChannel};

/// Someone who installed a beta on purpose keeps getting betas, so the installed or staged build widens the channel.
pub(crate) fn pick_update(
	versions: Vec<ProjectVersion>,
	current: &ProjectVersion,
	staged_id: Option<&str>,
	channel: ReleaseChannel,
) -> Option<ProjectVersion> {
	let staged = staged_id.and_then(|id| versions.iter().find(|version| version.id == id)).cloned();
	let baseline = staged.as_ref().filter(|staged| staged.published_at > current.published_at).unwrap_or(current);
	let allowed = [Some(current), staged.as_ref()]
		.into_iter()
		.flatten()
		.map(|version| ReleaseChannel::of(&version.channel))
		.fold(channel, Ord::max);
	versions
		.into_iter()
		.filter(|version| version.id != current.id && Some(version.id.as_str()) != staged_id)
		.filter(|version| ReleaseChannel::of(&version.channel) <= allowed)
		.filter(|version| version.published_at > baseline.published_at)
		.max_by_key(|version| version.published_at)
}

#[cfg(test)]
mod tests {
	use chrono::{TimeZone, Utc};

	use super::pick_update;
	use crate::model::{ProjectVersion, ReleaseChannel};

	fn version(id: &str, day: u32, channel: &str) -> ProjectVersion {
		ProjectVersion {
			id: id.to_owned(),
			project_id: "p".into(),
			name: id.to_owned(),
			version_number: id.to_owned(),
			mc_versions: Vec::new(),
			loaders: Vec::new(),
			file_name: format!("{id}.jar"),
			download_url: None,
			sha1: None,
			sha256: None,
			published_at: Utc.with_ymd_and_hms(2026, 1, day, 0, 0, 0).unwrap(),
			has_server_pack: false,
			channel: channel.to_owned(),
			downloads: 0,
			dependencies: Vec::new(),
		}
	}

	fn pick(versions: &[ProjectVersion], current: &ProjectVersion, staged: Option<&str>, channel: ReleaseChannel) -> Option<String> {
		pick_update(versions.to_vec(), current, staged, channel).map(|version| version.id)
	}

	#[test]
	fn the_release_channel_skips_newer_betas() {
		let current = version("1.0", 1, "release");
		let versions = [current.clone(), version("1.1", 2, "release"), version("1.2-beta", 3, "beta")];
		assert_eq!(pick(&versions, &current, None, ReleaseChannel::Release).as_deref(), Some("1.1"));
		assert_eq!(pick(&versions, &current, None, ReleaseChannel::Beta).as_deref(), Some("1.2-beta"));
	}

	#[test]
	fn an_installed_beta_follows_newer_betas() {
		let current = version("2.0-beta", 2, "beta");
		let versions = [version("1.0", 1, "release"), current.clone(), version("2.0-beta.2", 3, "beta"), version("2.0-alpha", 4, "alpha")];
		assert_eq!(pick(&versions, &current, None, ReleaseChannel::Release).as_deref(), Some("2.0-beta.2"));
	}

	#[test]
	fn an_older_build_is_never_offered() {
		let current = version("2.0", 5, "release");
		let versions = [version("1.0", 1, "release"), version("1.5", 3, "release")];
		assert_eq!(pick(&versions, &current, None, ReleaseChannel::Alpha), None);
	}

	#[test]
	fn a_staged_build_is_not_offered_again() {
		let current = version("1.0", 1, "release");
		let versions = [current.clone(), version("1.1", 2, "release")];
		assert_eq!(pick(&versions, &current, Some("1.1"), ReleaseChannel::Release), None);
		let newer = [current.clone(), version("1.1", 2, "release"), version("1.2", 3, "release")];
		assert_eq!(pick(&newer, &current, Some("1.1"), ReleaseChannel::Release).as_deref(), Some("1.2"));
	}
}
