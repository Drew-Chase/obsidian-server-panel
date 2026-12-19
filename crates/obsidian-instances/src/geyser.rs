//! Geyser lets Bedrock players join a Java server or proxy, and Floodgate lets them in without a Java account. Geyser
//! listens on a UDP port of its own, kept as an extra port and handed to Geyser at every launch with
//! `-DgeyserUdpPort`, which Geyser applies over its config file. Floodgate needs no port.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, InstanceId, Loader, Result};
use obsidian_net::Protocol;
use serde::Serialize;
use utoipa::ToSchema;

use crate::bedrock::DEFAULT_PORT;
use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::ports::{ExtraPort, NewExtraPort};
use crate::proxy::store as links;

pub const GEYSER_PORT_NAME: &str = "Bedrock (Geyser)";

/// How Geyser and Floodgate are installed for a server type: as plugins of a Bukkit server or proxy, or as mods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GeyserFlavor {
	Spigot,
	Velocity,
	Bungee,
	Fabric,
	NeoForge,
}

impl GeyserFlavor {
	/// Folia, Quilt, Forge, vanilla and custom jars have no Geyser build. Bedrock servers need none.
	pub fn of(loader: Loader) -> Option<Self> {
		match loader {
			Loader::Paper | Loader::Purpur | Loader::Spigot | Loader::CraftBukkit => Some(Self::Spigot),
			Loader::Velocity => Some(Self::Velocity),
			Loader::Waterfall | Loader::BungeeCord => Some(Self::Bungee),
			Loader::Fabric => Some(Self::Fabric),
			Loader::NeoForge => Some(Self::NeoForge),
			Loader::Vanilla | Loader::Quilt | Loader::Forge | Loader::Folia | Loader::Bedrock | Loader::Custom => None,
		}
	}

	pub fn is_mod(self) -> bool {
		matches!(self, Self::Fabric | Self::NeoForge)
	}
}

pub(crate) fn port_flag(port: u16) -> String {
	format!("-DgeyserUdpPort={port}")
}

/// A port reserved by hand for Geyser, for example from the extra port presets, is taken over instead of doubled.
fn names_geyser(name: &str) -> bool {
	name.to_ascii_lowercase().contains(GEYSER)
}

impl InstanceManager {
	pub async fn geyser_port(&self, id: InstanceId) -> Result<Option<ExtraPort>> {
		let port_id: Option<i64> = sqlx::query_scalar("SELECT port_id FROM geyser_bridges WHERE instance_id = ?")
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?;
		match port_id {
			Some(port_id) => Ok(self.extra_ports(id).await?.into_iter().find(|port| port.id == port_id)),
			None => Ok(None),
		}
	}

	/// Reserves Geyser's UDP port, or keeps the one already reserved. Without a port it tries 19132 and then the
	/// first free one, so two servers on one host never fight over Bedrock's default.
	pub async fn reserve_geyser_port(&self, id: InstanceId, port: Option<u16>) -> Result<ExtraPort> {
		let instance = self.get(id).await?;
		if GeyserFlavor::of(instance.loader).is_none() {
			return Err(CommonError::Invalid(format!("Geyser has no build for {}", instance.loader)));
		}
		if let Some(current) = self.geyser_port(id).await? {
			return match port.filter(|port| *port != current.port) {
				Some(port) => {
					let update = crate::ports::ExtraPortUpdate { port: Some(port), ..Default::default() };
					self.update_extra_port(id, current.id, update).await
				}
				None => Ok(current),
			};
		}
		let adopted = self.extra_ports(id).await?.into_iter().find(|extra| extra.protocol == Protocol::Udp && names_geyser(&extra.name));
		let created = match (adopted, port) {
			(Some(extra), None) => extra,
			(Some(extra), Some(port)) if extra.port == port => extra,
			(Some(extra), Some(port)) => {
				let update = crate::ports::ExtraPortUpdate { port: Some(port), ..Default::default() };
				self.update_extra_port(id, extra.id, update).await?
			}
			(None, port) => self.create_geyser_port(id, port).await?,
		};
		sqlx::query("INSERT INTO geyser_bridges (instance_id, port_id) VALUES (?, ?) ON CONFLICT (instance_id) DO UPDATE SET port_id = excluded.port_id")
			.bind(id)
			.bind(created.id)
			.execute(self.db.pool())
			.await?;
		Ok(created)
	}

	async fn create_geyser_port(&self, id: InstanceId, port: Option<u16>) -> Result<ExtraPort> {
		let wanted = |port| NewExtraPort { name: GEYSER_PORT_NAME.into(), protocol: Protocol::Udp, port, upnp: None };
		Ok(match port {
			Some(port) => self.add_extra_port(id, wanted(Some(port))).await?,
			None => match self.add_extra_port(id, wanted(Some(DEFAULT_PORT))).await {
				Ok(created) => created,
				Err(CommonError::Conflict(_) | CommonError::Invalid(_)) => self.add_extra_port(id, wanted(None)).await?,
				Err(error) => return Err(error),
			},
		})
	}

	/// Forgets Geyser's port. The plugins themselves are content and are removed from the Content tab.
	pub async fn release_geyser_port(&self, id: InstanceId) -> Result<()> {
		if let Some(port) = self.geyser_port(id).await? {
			self.remove_extra_port(id, port.id).await?;
		}
		sqlx::query("DELETE FROM geyser_bridges WHERE instance_id = ?").bind(id).execute(self.db.pool()).await?;
		Ok(())
	}

	pub(crate) async fn geyser_jvm_flag(&self, id: InstanceId) -> Option<String> {
		match self.geyser_port(id).await {
			Ok(port) => port.map(|port| port_flag(port.port)),
			Err(error) => {
				tracing::warn!(%error, instance = id, "could not read Geyser's port");
				None
			}
		}
	}

	pub async fn geyser_status(&self, id: InstanceId) -> Result<GeyserStatus> {
		let instance = self.get(id).await?;
		let flavor = GeyserFlavor::of(instance.loader);
		let (geyser_installed, floodgate_installed) = match flavor {
			Some(flavor) => (
				has_jar(&instance.directory, flavor, GEYSER).await?,
				has_jar(&instance.directory, flavor, FLOODGATE).await?,
			),
			None => (false, false),
		};
		let linked_proxy = links::link_of_server(self.db.pool(), id).await?.map(|link| link.proxy_id);
		Ok(GeyserStatus { flavor, port: self.geyser_port(id).await?, geyser_installed, floodgate_installed, linked_proxy })
	}

	/// Floodgate on a proxy and on its servers must share one key, or the servers turn Bedrock players away. The proxy
	/// writes the key on its first start, so it is copied to each linked server before that server starts.
	pub(crate) async fn share_floodgate_key(&self, proxy: &Instance, server: &Instance) -> Result<()> {
		let (Some(proxy_flavor), Some(server_flavor)) = (GeyserFlavor::of(proxy.loader), GeyserFlavor::of(server.loader)) else {
			return Ok(());
		};
		if !has_jar(&server.directory, server_flavor, FLOODGATE).await? {
			return Ok(());
		}
		let key = match tokio::fs::read(floodgate_dir(&proxy.directory, proxy_flavor).join(FLOODGATE_KEY)).await {
			Ok(key) => key,
			Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
			Err(error) => return Err(error.into()),
		};
		let target = floodgate_dir(&server.directory, server_flavor);
		if tokio::fs::read(target.join(FLOODGATE_KEY)).await.is_ok_and(|current| current == key) {
			return Ok(());
		}
		tokio::fs::create_dir_all(&target).await?;
		tokio::fs::write(target.join(FLOODGATE_KEY), key).await?;
		Ok(())
	}
}

const GEYSER: &str = "geyser";
const FLOODGATE: &str = "floodgate";
const FLOODGATE_KEY: &str = "key.pem";

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct GeyserStatus {
	/// None when Geyser has no build for this server type.
	pub flavor: Option<GeyserFlavor>,
	/// The UDP port Bedrock players join on, once Geyser is set up.
	pub port: Option<ExtraPort>,
	pub geyser_installed: bool,
	pub floodgate_installed: bool,
	/// The proxy this server is linked to. Bedrock players should then join through Geyser on the proxy.
	pub linked_proxy: Option<InstanceId>,
}

fn content_dir(directory: &Path, flavor: GeyserFlavor) -> PathBuf {
	directory.join(if flavor.is_mod() { "mods" } else { "plugins" })
}

fn floodgate_dir(directory: &Path, flavor: GeyserFlavor) -> PathBuf {
	directory.join(if flavor.is_mod() { "config" } else { "plugins" }).join(FLOODGATE)
}

fn is_bridge_jar(file_name: &str, prefix: &str) -> bool {
	let name = file_name.to_ascii_lowercase();
	name.starts_with(prefix) && name.ends_with(".jar")
}

/// Geyser and Floodgate jars are named after themselves on every platform, which also finds a jar uploaded by hand.
async fn has_jar(directory: &Path, flavor: GeyserFlavor, prefix: &str) -> Result<bool> {
	let mut entries = match tokio::fs::read_dir(content_dir(directory, flavor)).await {
		Ok(entries) => entries,
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
		Err(error) => return Err(error.into()),
	};
	while let Some(entry) = entries.next_entry().await? {
		if is_bridge_jar(&entry.file_name().to_string_lossy(), prefix) {
			return Ok(true);
		}
	}
	Ok(false)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_server_type_has_a_known_geyser_build_or_none() {
		assert_eq!(GeyserFlavor::of(Loader::Purpur), Some(GeyserFlavor::Spigot));
		assert_eq!(GeyserFlavor::of(Loader::Waterfall), Some(GeyserFlavor::Bungee));
		assert!(GeyserFlavor::of(Loader::Fabric).is_some_and(GeyserFlavor::is_mod));
		assert_eq!(GeyserFlavor::of(Loader::Bedrock), None);
		assert_eq!(GeyserFlavor::of(Loader::Folia), None);
		assert_eq!(port_flag(19132), "-DgeyserUdpPort=19132");
		assert!(names_geyser("Geyser") && names_geyser(GEYSER_PORT_NAME) && !names_geyser("Simple Voice Chat"));
	}

	#[tokio::test]
	async fn floodgate_keys_follow_the_proxy() {
		let dir = tempfile::tempdir().unwrap();
		let (proxy, server) = (dir.path().join("proxy"), dir.path().join("server"));
		std::fs::create_dir_all(proxy.join("plugins/floodgate")).unwrap();
		std::fs::create_dir_all(server.join("mods")).unwrap();
		std::fs::write(proxy.join("plugins/floodgate/key.pem"), b"key").unwrap();
		assert!(!has_jar(&server, GeyserFlavor::Fabric, FLOODGATE).await.unwrap());
		std::fs::write(server.join("mods/Floodgate-Fabric-2.2.4.jar"), b"").unwrap();
		std::fs::write(server.join("mods/geyser-fabric.jar.disabled"), b"").unwrap();
		assert!(has_jar(&server, GeyserFlavor::Fabric, FLOODGATE).await.unwrap());
		assert!(!has_jar(&server, GeyserFlavor::Fabric, GEYSER).await.unwrap());
		assert_eq!(floodgate_dir(&server, GeyserFlavor::Fabric), server.join("config/floodgate"));
		assert_eq!(floodgate_dir(&proxy, GeyserFlavor::Velocity), proxy.join("plugins/floodgate"));
	}
}
