use obsidian_common::{CommonError, Loader, Result};

use crate::model::{Instance, UpdateInstance};

pub(crate) struct SoftwareChange {
	pub loader: Loader,
	pub mc_version: String,
	pub loader_version: Option<String>,
}

/// Refuses a version its loader can never install, such as a release Mojang published no server for.
pub(crate) fn ensure_installable(loader: Loader, mc_version: &str) -> Result<()> {
	obsidian_loaders::never_installable(loader, mc_version).map_or(Ok(()), |reason| Err(CommonError::Invalid(reason)))
}

pub(crate) fn software_change(current: &Instance, patch: &UpdateInstance) -> Result<Option<SoftwareChange>> {
	let loader = patch.loader.unwrap_or(current.loader);
	let mc_version = patch
		.mc_version
		.as_deref()
		.map_or_else(|| current.mc_version.clone(), |version| version.trim().to_owned());
	let loader_version = match &patch.loader_version {
		Some(version) => version
			.as_deref()
			.map(str::trim)
			.filter(|version| !version.is_empty())
			.map(str::to_owned),
		None => current.loader_version.clone(),
	};
	if loader == current.loader && mc_version == current.mc_version && loader_version == current.loader_version {
		return Ok(None);
	}
	if current.imported && !patch.override_import {
		return Err(CommonError::Invalid(
			"an imported server's software is set by its own installer; set override_import to replace it".into(),
		));
	}
	if loader == Loader::Custom {
		return Err(CommonError::Invalid("a custom server jar is uploaded, not installed".into()));
	}
	if loader.is_proxy() != current.loader.is_proxy() {
		return Err(CommonError::Invalid(
			"a proxy cannot become a game server or the other way round; create a new server instead".into(),
		));
	}
	if loader.is_bedrock() != current.loader.is_bedrock() {
		return Err(CommonError::Invalid(
			"a Bedrock server cannot switch to Java Edition software or the other way round; create a new server instead".into(),
		));
	}
	if mc_version.is_empty() {
		return Err(CommonError::Invalid("a Minecraft version is required".into()));
	}
	obsidian_loaders::validate_version(&mc_version)?;
	if let Some(version) = &loader_version {
		obsidian_loaders::validate_version(version)?;
	}
	Ok(Some(SoftwareChange {
		loader,
		mc_version,
		loader_version,
	}))
}

#[cfg(test)]
mod tests {
	use std::path::PathBuf;

	use chrono::Utc;
	use obsidian_common::Loader;

	use super::software_change;
	use crate::model::{Instance, UpdateInstance};

	fn instance() -> Instance {
		Instance {
			id: 1,
			owner_id: 1,
			name: "survival".into(),
			slug: "survival".into(),
			loader: Loader::Fabric,
			mc_version: "1.21.4".into(),
			loader_version: Some("0.16.9".into()),
			java_runtime_id: None,
			jvm_args: String::new(),
			minecraft_args: "--nogui".into(),
			memory_min_mb: 1024,
			memory_max_mb: 2048,
			port: 25565,
			upnp_enabled: false,
			rcon_enabled: true,
			rcon_port: Some(25600),
			auto_start: false,
			crash_restart: false,
			wake_on_join: false,
			memory_limit_mb: None,
			disk_limit_gb: None,
			imported: false,
			script_ack_digest: None,
			icon_path: None,
			banner_path: None,
			directory: PathBuf::from("/tmp/instance"),
			created_at: Utc::now(),
			updated_at: Utc::now(),
		}
	}

	#[test]
	fn unchanged_software_is_not_a_change() {
		let patch = UpdateInstance {
			name: Some("renamed".into()),
			..Default::default()
		};
		assert!(software_change(&instance(), &patch).unwrap().is_none());
	}

	#[test]
	fn imported_servers_need_an_override_to_change_software() {
		let mut imported = instance();
		imported.imported = true;
		let patch = UpdateInstance {
			mc_version: Some("1.21.5".into()),
			..Default::default()
		};
		assert!(software_change(&imported, &patch).is_err());

		let forced = UpdateInstance {
			override_import: true,
			..patch
		};
		let change = software_change(&imported, &forced).unwrap().unwrap();
		assert_eq!(change.mc_version, "1.21.5");
	}

	#[test]
	fn versions_older_than_mojangs_first_server_are_refused() {
		for (loader, version) in [(Loader::Vanilla, "1.2.4"), (Loader::Vanilla, "1.0"), (Loader::Forge, "1.1")] {
			assert!(matches!(super::ensure_installable(loader, version), Err(obsidian_common::CommonError::Invalid(_))), "{version}");
		}
		for (loader, version) in [(Loader::Vanilla, "1.2.5"), (Loader::Forge, "1.7.10"), (Loader::Vanilla, "26.4.1"), (Loader::Fabric, "1.0")] {
			assert!(super::ensure_installable(loader, version).is_ok(), "{version}");
		}
	}

	#[test]
	fn loader_version_can_be_cleared_for_vanilla() {
		let patch = UpdateInstance {
			loader: Some(Loader::Vanilla),
			loader_version: Some(None),
			..Default::default()
		};
		let change = software_change(&instance(), &patch).unwrap().unwrap();
		assert_eq!(change.loader, Loader::Vanilla);
		assert_eq!(change.loader_version, None);
	}

	#[test]
	fn custom_loader_and_malformed_versions_are_rejected() {
		let custom = UpdateInstance {
			loader: Some(Loader::Custom),
			..Default::default()
		};
		assert!(software_change(&instance(), &custom).is_err());
		let malformed = UpdateInstance {
			mc_version: Some("1.21 4".into()),
			..Default::default()
		};
		assert!(software_change(&instance(), &malformed).is_err());
		let empty = UpdateInstance {
			mc_version: Some("  ".into()),
			..Default::default()
		};
		assert!(software_change(&instance(), &empty).is_err());
	}

	#[test]
	fn a_server_cannot_turn_into_a_proxy() {
		let proxy = UpdateInstance { loader: Some(Loader::Velocity), mc_version: Some("3.4.0".into()), ..Default::default() };
		assert!(software_change(&instance(), &proxy).is_err());
	}
}
