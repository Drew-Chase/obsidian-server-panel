use serde::{Deserialize, Serialize};
use strum::{Display, EnumString};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Display, EnumString)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Loader {
	Vanilla,
	Fabric,
	Quilt,
	Forge,
	NeoForge,
	Paper,
	Purpur,
	Folia,
	Spigot,
	CraftBukkit,
	Velocity,
	Waterfall,
	BungeeCord,
	Bedrock,
	Custom,
}

impl Loader {
	/// A proxy forwards players to game servers. Its version is the proxy's own, not a Minecraft version, and it has no
	/// world, `server.properties` or RCON.
	pub const fn is_proxy(self) -> bool {
		matches!(self, Self::Velocity | Self::Waterfall | Self::BungeeCord)
	}

	/// Servers that run Bukkit plugins and read `spigot.yml`.
	pub const fn is_bukkit(self) -> bool {
		matches!(self, Self::Paper | Self::Purpur | Self::Folia | Self::Spigot | Self::CraftBukkit)
	}

	/// Bedrock Dedicated Server is a native program, not Java: it has no JVM, mods, plugins, RCON or world map, and its
	/// game port is UDP.
	pub const fn is_bedrock(self) -> bool {
		matches!(self, Self::Bedrock)
	}

	/// Paper and its forks, which read Paper's own configuration files.
	pub const fn is_paper(self) -> bool {
		matches!(self, Self::Paper | Self::Purpur | Self::Folia)
	}
}

#[cfg(test)]
mod tests {
	use std::str::FromStr;

	use super::Loader;

	#[test]
	fn proxy_kinds_round_trip_by_name() {
		for (loader, name) in [(Loader::Velocity, "velocity"), (Loader::Waterfall, "waterfall"), (Loader::BungeeCord, "bungee_cord"), (Loader::Folia, "folia"), (Loader::Bedrock, "bedrock")] {
			assert_eq!(loader.to_string(), name);
			assert_eq!(Loader::from_str(name).unwrap(), loader);
			assert_eq!(serde_json::to_string(&loader).unwrap(), format!("\"{name}\""));
		}
	}

	#[test]
	fn only_proxies_are_proxies() {
		assert!(Loader::Velocity.is_proxy() && Loader::Waterfall.is_proxy() && Loader::BungeeCord.is_proxy());
		assert!(!Loader::Folia.is_proxy() && !Loader::Paper.is_proxy());
		assert!(Loader::Folia.is_paper() && Loader::Folia.is_bukkit());
		assert!(!Loader::Spigot.is_paper() && Loader::Spigot.is_bukkit());
		assert!(Loader::Bedrock.is_bedrock() && !Loader::Bedrock.is_proxy() && !Loader::Bedrock.is_bukkit());
	}
}
