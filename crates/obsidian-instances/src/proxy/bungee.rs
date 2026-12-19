//! Edits BungeeCord's and Waterfall's `config.yml`. They fill in every setting left out, so a missing file needs only
//! the keys the panel owns.

use std::collections::BTreeMap;

use obsidian_common::Result;
use yaml_edit::YamlValue;

use super::{Forwarding, ProxyPlan, yaml};

pub(crate) const CONFIG: &str = "config.yml";
const DEFAULT_HOST: &str = "0.0.0.0";

pub(crate) fn edit(text: &str, plan: &ProxyPlan) -> Result<String> {
	yaml::edit(text, CONFIG, |config| {
		let host = config
			.get("listeners[0].host")
			.and_then(|bind| bind.rsplit_once(':').map(|(host, _)| host.to_owned()))
			.filter(|host| !host.is_empty())
			.unwrap_or_else(|| DEFAULT_HOST.to_owned());
		config.set("listeners[0].host", format!("{host}:{}", plan.port))?;
		if plan.servers.is_empty() {
			return Ok(());
		}
		config.set("ip_forward", plan.forwarding == Forwarding::Legacy)?;
		let servers: BTreeMap<String, YamlValue> = plan
			.servers
			.iter()
			.map(|server| {
				let entry = BTreeMap::from([
					("address".to_owned(), YamlValue::scalar(server.address())),
					("motd".to_owned(), YamlValue::scalar(server.name.as_str())),
					("restricted".to_owned(), YamlValue::scalar(false)),
				]);
				(server.name.clone(), YamlValue::Mapping(entry))
			})
			.collect();
		config.remove("servers")?;
		config.set("servers", servers)?;
		let priorities: Vec<YamlValue> = plan.fallbacks().map(YamlValue::scalar).collect();
		config.remove("listeners[0].priorities")?;
		config.set("listeners[0].priorities", priorities)
	})
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::proxy::PlannedServer;

	const SAMPLE: &str = "server_connect_timeout: 5000
listeners:
- query_port: 25577
  motd: '&1Another Bungee server'
  priorities:
  - lobby
  host: 0.0.0.0:25577
  forced_hosts:
    pvp.md-5.net: pvp
ip_forward: false
servers:
  lobby:
    motd: '&1Just another BungeeCord - Forced Host'
    address: localhost:25565
    restricted: false
";

	fn plan() -> ProxyPlan {
		ProxyPlan {
			port: 25565,
			forwarding: Forwarding::Legacy,
			servers: vec![
				PlannedServer { name: "survival".into(), port: 25570, fallback: false },
				PlannedServer { name: "hub".into(), port: 25571, fallback: true },
			],
		}
	}

	fn read(text: &str, path: &str) -> Option<String> {
		let mut found = None;
		yaml::edit(text, CONFIG, |config| {
			found = config.get(path);
			Ok(())
		})
		.unwrap();
		found
	}

	#[test]
	fn links_become_servers_and_priorities() {
		let edited = edit(SAMPLE, &plan()).unwrap();
		assert_eq!(read(&edited, "listeners[0].host").as_deref(), Some("0.0.0.0:25565"));
		assert_eq!(read(&edited, "ip_forward").as_deref(), Some("true"));
		assert_eq!(read(&edited, "servers.survival.address").as_deref(), Some("127.0.0.1:25570"));
		assert_eq!(read(&edited, "servers.hub.address").as_deref(), Some("127.0.0.1:25571"));
		assert_eq!(read(&edited, "servers.lobby"), None);
		assert_eq!(read(&edited, "listeners[0].priorities[0]").as_deref(), Some("hub"));
		assert_eq!(read(&edited, "listeners[0].priorities[1]"), None);
		assert_eq!(read(&edited, "listeners[0].query_port").as_deref(), Some("25577"));
		assert_eq!(read(&edited, "server_connect_timeout").as_deref(), Some("5000"));
	}

	#[test]
	fn a_missing_config_gets_a_listener_and_the_servers() {
		let edited = edit("", &plan()).unwrap();
		assert_eq!(read(&edited, "listeners[0].host").as_deref(), Some("0.0.0.0:25565"), "{edited}");
		assert_eq!(read(&edited, "servers.hub.address").as_deref(), Some("127.0.0.1:25571"), "{edited}");
	}
}
