//! Edits `velocity.toml` in place, so Velocity's comments and the settings the panel does not own survive.

use std::path::Path;

use obsidian_common::{CommonError, Result};
use toml_edit::{Array, Document, Item, Table, value};

use super::ProxyPlan;

pub(crate) const CONFIG: &str = "velocity.toml";
pub(crate) const SECRET_FILE: &str = "forwarding.secret";
const DEFAULT_CONFIG: &str = "default-velocity.toml";
const DEFAULT_HOST: &str = "0.0.0.0";

pub(crate) fn edit(text: &str, plan: &ProxyPlan) -> Result<String> {
	let mut doc: Document =
		text.parse().map_err(|error| CommonError::Invalid(format!("{CONFIG} is not valid TOML: {error}")))?;
	let host = doc
		.get("bind")
		.and_then(Item::as_str)
		.and_then(|bind| bind.rsplit_once(':'))
		.map_or(DEFAULT_HOST, |(host, _)| host)
		.to_owned();
	doc["bind"] = value(format!("{host}:{}", plan.port));
	if plan.servers.is_empty() {
		return Ok(doc.to_string());
	}
	doc["player-info-forwarding-mode"] = value(plan.forwarding.velocity_name());
	doc["forwarding-secret-file"] = value(SECRET_FILE);
	let mut servers = Table::new();
	for server in &plan.servers {
		servers[server.name.as_str()] = value(server.address());
	}
	servers["try"] = value(plan.fallbacks().collect::<Array>());
	doc["servers"] = Item::Table(servers);
	prune_forced_hosts(&mut doc, plan);
	Ok(doc.to_string())
}

/// Velocity refuses to start when a forced host names a server it does not know.
fn prune_forced_hosts(doc: &mut Document, plan: &ProxyPlan) {
	let Some(hosts) = doc.get_mut("forced-hosts").and_then(Item::as_table_mut) else { return };
	hosts.retain(|_, targets| {
		let Some(targets) = targets.as_array_mut() else { return false };
		targets.retain(|target| target.as_str().is_some_and(|name| plan.servers.iter().any(|server| server.name == name)));
		!targets.is_empty()
	});
}

/// The jar carries the config Velocity writes on its first start. Starting from it keeps every default Velocity expects.
pub(crate) async fn default_config(jar: &Path) -> Option<String> {
	let jar = jar.to_owned();
	tokio::task::spawn_blocking(move || {
		let file = std::fs::File::open(jar).ok()?;
		let mut archive = zip::ZipArchive::new(file).ok()?;
		let entry = archive.by_name(DEFAULT_CONFIG).ok()?;
		std::io::read_to_string(entry).ok()
	})
	.await
	.ok()
	.flatten()
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::proxy::{Forwarding, PlannedServer};

	const SAMPLE: &str = r#"# Config version. Do not change this
config-version = "2.7"

# What port should the proxy be bound to?
bind = "10.0.0.5:25577"
player-info-forwarding-mode = "NONE"
forwarding-secret-file = "/etc/elsewhere"

[servers]
# Configure your servers here.
lobby = "127.0.0.1:30066"
factions = "127.0.0.1:30067"
try = ["lobby"]

[forced-hosts]
"lobby.example.com" = ["lobby"]
"mixed.example.com" = ["factions", "survival"]

[advanced]
compression-threshold = 256
"#;

	fn plan(servers: Vec<PlannedServer>) -> ProxyPlan {
		ProxyPlan { port: 25565, forwarding: Forwarding::Modern, servers }
	}

	fn survival() -> PlannedServer {
		PlannedServer { name: "survival".into(), port: 25570, fallback: true }
	}

	#[test]
	fn links_replace_the_servers_and_keep_everything_else() {
		let edited = edit(SAMPLE, &plan(vec![survival(), PlannedServer { name: "creative".into(), port: 25571, fallback: false }])).unwrap();
		let doc: Document = edited.parse().unwrap();
		assert_eq!(doc["bind"].as_str(), Some("10.0.0.5:25565"));
		assert_eq!(doc["player-info-forwarding-mode"].as_str(), Some("MODERN"));
		assert_eq!(doc["forwarding-secret-file"].as_str(), Some("forwarding.secret"));
		assert_eq!(doc["servers"]["survival"].as_str(), Some("127.0.0.1:25570"));
		assert_eq!(doc["servers"]["creative"].as_str(), Some("127.0.0.1:25571"));
		assert!(doc["servers"].get("lobby").is_none());
		let tries: Vec<&str> = doc["servers"]["try"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
		assert_eq!(tries, ["survival"]);
		assert!(doc["forced-hosts"].get("lobby.example.com").is_none());
		let mixed: Vec<&str> = doc["forced-hosts"]["mixed.example.com"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
		assert_eq!(mixed, ["survival"]);
		assert_eq!(doc["advanced"]["compression-threshold"].as_integer(), Some(256));
		assert!(edited.contains("# What port should the proxy be bound to?"));
	}

	#[test]
	fn without_links_only_the_port_changes() {
		let edited = edit(SAMPLE, &plan(Vec::new())).unwrap();
		let doc: Document = edited.parse().unwrap();
		assert_eq!(doc["bind"].as_str(), Some("10.0.0.5:25565"));
		assert_eq!(doc["servers"]["lobby"].as_str(), Some("127.0.0.1:30066"));
		assert_eq!(doc["player-info-forwarding-mode"].as_str(), Some("NONE"));
	}

	#[test]
	fn an_empty_file_gets_a_bind_address() {
		let doc: Document = edit("", &plan(vec![survival()])).unwrap().parse().unwrap();
		assert_eq!(doc["bind"].as_str(), Some("0.0.0.0:25565"));
		assert_eq!(doc["servers"]["survival"].as_str(), Some("127.0.0.1:25570"));
	}
}
