//! Behind the router every connection comes from the agent, so servers that understand PROXY protocol v2 are told to
//! expect it and see each player's real address. A server that expects the header refuses connections without it,
//! so the route only asks the router for the header when this module turned it on.

use obsidian_common::{CommonError, InstanceId, Loader, Result};
use toml_edit::{Document, Item, Table, value};

use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::proxy::backend::{PAPER_GLOBAL, edit_file};
use crate::proxy::forwarding::uses_paper_global;
use crate::proxy::{velocity, yaml};

const PAPER_KEY: &str = "proxies.proxy-protocol";
const VELOCITY_SECTION: &str = "advanced";
const VELOCITY_KEY: &str = "haproxy-protocol";

/// Paper and its forks read `proxies.proxy-protocol` from `config/paper-global.yml`, which exists from 1.19. Velocity
/// reads `haproxy-protocol`. Vanilla, Fabric, Forge and Spigot have no setting for it.
pub(crate) fn supported(loader: Loader, mc_version: &str) -> bool {
	match loader {
		Loader::Paper | Loader::Purpur | Loader::Folia => uses_paper_global(mc_version),
		Loader::Velocity => true,
		_ => false,
	}
}

impl InstanceManager {
	/// Whether the server is set to expect the header: hosted, supported, and reached through the router rather than
	/// through a proxy of its own, which connects without one.
	pub(crate) async fn wants_proxy_protocol(&self, instance: &Instance) -> Result<bool> {
		if !self.is_hosted() || !supported(instance.loader, &instance.mc_version) {
			return Ok(false);
		}
		let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM proxy_links WHERE server_id = ?)")
			.bind(instance.id)
			.fetch_one(self.db.pool())
			.await?;
		Ok(!linked)
	}

	pub(crate) fn set_proxy_protocol(&self, id: InstanceId, enabled: bool) {
		if let Some(live) = self.live().get_mut(&id) {
			live.proxy_protocol = enabled;
		}
	}

	/// Whether the router should send the header. A running server keeps what it was launched with; any other server
	/// gets the setting at its next launch, and the sleep listener reads connections either way.
	pub(crate) fn route_proxy_protocol(&self, id: InstanceId, loader: Loader, mc_version: &str) -> bool {
		let running = self.live().get(&id).filter(|live| crate::live::is_active(live.status.state)).map(|live| live.proxy_protocol);
		running.unwrap_or_else(|| self.is_hosted() && supported(loader, mc_version))
	}

	/// What a server reattached after a panel restart was launched with, read back from its config, since it may have
	/// started before hosted mode or before its proxy links changed.
	pub(crate) async fn configured_proxy_protocol(&self, instance: &Instance) -> bool {
		if !self.is_hosted() || !supported(instance.loader, &instance.mc_version) {
			return false;
		}
		let file = match instance.loader {
			Loader::Velocity => velocity::CONFIG,
			_ => PAPER_GLOBAL,
		};
		let Ok(text) = tokio::fs::read_to_string(instance.directory.join(file)).await else {
			return false;
		};
		enabled_in(instance.loader, &text)
	}

	/// Writes the setting before a launch. Outside hosted mode the files are left as the owner set them.
	pub(crate) async fn write_proxy_protocol(&self, instance: &Instance) -> Result<bool> {
		if !self.is_hosted() || !supported(instance.loader, &instance.mc_version) {
			return Ok(false);
		}
		let wanted = self.wants_proxy_protocol(instance).await?;
		let dir = &instance.directory;
		match instance.loader {
			Loader::Velocity => {
				edit_file(&dir.join(velocity::CONFIG), wanted, |text| set_velocity(text, wanted)).await?;
			}
			_ => {
				edit_file(&dir.join(PAPER_GLOBAL), wanted, |text| yaml::edit(text, PAPER_GLOBAL, |config| config.set(PAPER_KEY, wanted)))
					.await?;
			}
		}
		Ok(wanted)
	}
}

fn enabled_in(loader: Loader, text: &str) -> bool {
	match loader {
		Loader::Velocity => text
			.parse::<Document>()
			.ok()
			.and_then(|doc| doc.get(VELOCITY_SECTION)?.get(VELOCITY_KEY)?.as_bool())
			.unwrap_or(false),
		_ => {
			let mut enabled = false;
			let _ = yaml::edit(text, PAPER_GLOBAL, |config| {
				enabled = config.get(PAPER_KEY).is_some_and(|value| value == "true");
				Ok(())
			});
			enabled
		}
	}
}

fn set_velocity(text: &str, enabled: bool) -> Result<String> {
	let mut doc: Document =
		text.parse().map_err(|error| CommonError::Invalid(format!("{} is not valid TOML: {error}", velocity::CONFIG)))?;
	let advanced = doc.entry(VELOCITY_SECTION).or_insert_with(|| Item::Table(Table::new()));
	let Some(advanced) = advanced.as_table_like_mut() else {
		return Err(CommonError::Invalid(format!("{VELOCITY_SECTION} in {} is not a table", velocity::CONFIG)));
	};
	advanced.insert(VELOCITY_KEY, value(enabled));
	Ok(doc.to_string())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_servers_with_a_setting_are_supported() {
		assert!(supported(Loader::Paper, "1.21.4"));
		assert!(supported(Loader::Folia, "26.1"));
		assert!(!supported(Loader::Paper, "1.18.2"));
		assert!(supported(Loader::Velocity, "3.4.0"));
		for loader in [Loader::Vanilla, Loader::Fabric, Loader::Forge, Loader::NeoForge, Loader::Spigot, Loader::Quilt] {
			assert!(!supported(loader, "1.21.4"), "{loader}");
		}
	}

	#[test]
	fn velocity_keeps_its_other_advanced_settings() {
		let text = "bind = \"0.0.0.0:25565\"\n\n[advanced]\n# Compression\ncompression-threshold = 256\nhaproxy-protocol = false\n";
		let edited = set_velocity(text, true).unwrap();
		let doc: Document = edited.parse().unwrap();
		assert_eq!(doc["advanced"]["haproxy-protocol"].as_bool(), Some(true));
		assert_eq!(doc["advanced"]["compression-threshold"].as_integer(), Some(256));
		assert!(edited.contains("# Compression"));
	}

	#[test]
	fn a_reattached_server_reports_what_its_config_says() {
		assert!(enabled_in(Loader::Velocity, &set_velocity("bind = \"0.0.0.0:25565\"\n", true).unwrap()));
		assert!(!enabled_in(Loader::Velocity, "bind = \"0.0.0.0:25565\"\n"));
		assert!(enabled_in(Loader::Paper, "proxies:\n  proxy-protocol: true\n"));
		assert!(!enabled_in(Loader::Paper, "proxies:\n  proxy-protocol: false\n"));
		assert!(!enabled_in(Loader::Paper, ""));
	}

	#[test]
	fn velocity_without_an_advanced_section_gets_one() {
		let doc: Document = set_velocity("bind = \"0.0.0.0:25565\"\n", true).unwrap().parse().unwrap();
		assert_eq!(doc["advanced"]["haproxy-protocol"].as_bool(), Some(true));
	}

	#[test]
	fn paper_global_gets_the_proxy_setting() {
		let text = "proxies:\n  velocity:\n    enabled: false\n";
		let edited = yaml::edit(text, PAPER_GLOBAL, |config| config.set(PAPER_KEY, true)).unwrap();
		yaml::edit(&edited, PAPER_GLOBAL, |config| {
			assert_eq!(config.get(PAPER_KEY).as_deref(), Some("true"));
			assert_eq!(config.get("proxies.velocity.enabled").as_deref(), Some("false"));
			Ok(())
		})
		.unwrap();
	}
}
