//! The guided Geyser setup: Geyser and optionally Floodgate from Modrinth, with their required dependencies, plus the
//! UDP port Geyser listens on.

use obsidian_common::{CommonError, Result, UserId};
use obsidian_instances::{GeyserFlavor, GeyserStatus, InstanceManager};
use serde::Deserialize;
use utoipa::ToSchema;

use super::{ContentManager, compat, store};
use crate::model::VersionFilter;
use crate::platform::{Kind, Platform};

const GEYSER_PROJECT: &str = "geyser";
const FLOODGATE_PROJECT: &str = "floodgate";

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct GeyserSetup {
	/// The UDP port Bedrock players join on. None keeps the current one, or takes 19132 or the first free port.
	#[serde(default)]
	pub port: Option<u16>,
	/// Floodgate lets Bedrock players join without a Java Edition account.
	#[serde(default)]
	pub floodgate: bool,
}

impl ContentManager {
	/// Installs only what is missing, so running it again just moves the port or adds Floodgate.
	pub async fn setup_geyser(
		&self,
		instances: &InstanceManager,
		instance_id: i64,
		setup: &GeyserSetup,
		owner: Option<UserId>,
	) -> Result<GeyserStatus> {
		let status = instances.geyser_status(instance_id).await?;
		let flavor = status
			.flavor
			.ok_or_else(|| CommonError::Invalid("Geyser has no build for this server type".into()))?;
		instances.reserve_geyser_port(instance_id, setup.port).await?;
		if !status.geyser_installed {
			self.add_bridge(instance_id, flavor, GEYSER_PROJECT, owner).await?;
		}
		if setup.floodgate && !status.floodgate_installed {
			self.add_bridge(instance_id, flavor, FLOODGATE_PROJECT, owner).await?;
		}
		instances.geyser_status(instance_id).await
	}

	/// The plugin builds follow the Java protocol rather than one game version, and run on older servers through
	/// ViaVersion, so a plugin falls back to the newest build for the loader. The mods are tied to their game version.
	async fn add_bridge(&self, instance_id: i64, flavor: GeyserFlavor, project: &str, owner: Option<UserId>) -> Result<()> {
		let (loader, mc_version) = store::java_instance(self.db.pool(), instance_id).await?;
		let project = self.provider(Platform::Modrinth)?.project(project).await?;
		let mut filter = VersionFilter {
			mc_version: compat::game_version(loader, &mc_version),
			loader: Some(loader),
			kind: Some(Kind::Mod),
		};
		match self.quick_install(instance_id, Platform::Modrinth, &filter, &project.id, None, owner).await {
			Err(CommonError::NotFound(_)) if !flavor.is_mod() && filter.mc_version.is_some() => {
				filter.mc_version = None;
				self.quick_install(instance_id, Platform::Modrinth, &filter, &project.id, None, owner).await?;
			}
			outcome => {
				outcome?;
			}
		}
		Ok(())
	}
}
