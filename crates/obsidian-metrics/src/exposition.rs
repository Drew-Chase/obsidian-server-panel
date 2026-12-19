use std::sync::atomic::AtomicU64;

use obsidian_common::{CommonError, InstanceId, Result};
use prometheus_client::encoding::text::encode;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use prometheus_client::registry::Registry;

pub const CONTENT_TYPE: &str = "application/openmetrics-text; version=1.0.0; charset=utf-8";

/// `instance` is left free, because Prometheus sets it to the scrape target.
type Labels = Vec<(&'static str, String)>;
type Gauges = Family<Labels, Gauge<f64, AtomicU64>>;

/// What one server reports right now.
#[derive(Debug, Clone, Default)]
pub struct ServerReading {
	pub id: InstanceId,
	pub name: String,
	pub running: bool,
	pub cpu_percent: f32,
	pub memory_bytes: u64,
	pub memory_limit_bytes: u64,
	pub players_online: Option<u32>,
	pub players_max: Option<u32>,
	pub tps: Option<f32>,
	pub mspt: Option<f32>,
}

struct Metric {
	name: &'static str,
	help: &'static str,
	read: fn(&ServerReading) -> Option<f64>,
}

const METRICS: [Metric; 8] = [
	Metric { name: "obsidian_server_up", help: "1 while the server is running", read: |server| Some(f64::from(u8::from(server.running))) },
	Metric { name: "obsidian_server_cpu_percent", help: "CPU use as a share of the whole host", read: |server| running(server, f64::from(server.cpu_percent)) },
	Metric { name: "obsidian_server_memory_bytes", help: "Resident memory of the Java process", read: |server| running(server, server.memory_bytes as f64) },
	Metric { name: "obsidian_server_memory_limit_bytes", help: "Maximum heap given to the server", read: |server| Some(server.memory_limit_bytes as f64) },
	Metric { name: "obsidian_server_players_online", help: "Players online", read: |server| server.players_online.map(f64::from) },
	Metric { name: "obsidian_server_players_max", help: "Player slots", read: |server| server.players_max.map(f64::from) },
	Metric { name: "obsidian_server_tps", help: "Ticks per second", read: |server| server.tps.map(f64::from) },
	Metric { name: "obsidian_server_mspt", help: "Milliseconds per tick", read: |server| server.mspt.map(f64::from) },
];

fn running(server: &ServerReading, value: f64) -> Option<f64> {
	server.running.then_some(value)
}

/// The readings in the OpenMetrics text format, served as [`CONTENT_TYPE`].
pub fn exposition(servers: &[ServerReading]) -> Result<String> {
	let mut registry = Registry::default();
	for metric in &METRICS {
		let gauges = Gauges::default();
		for server in servers {
			if let Some(value) = (metric.read)(server) {
				gauges.get_or_create(&labels(server)).set(value);
			}
		}
		registry.register(metric.name, metric.help, gauges);
	}
	let mut text = String::new();
	encode(&mut text, &registry).map_err(|error| CommonError::Other(format!("could not encode metrics: {error}")))?;
	Ok(text)
}

fn labels(server: &ServerReading) -> Labels {
	vec![("server_id", server.id.to_string()), ("server", server.name.clone())]
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stopped_servers_report_only_their_state_and_limit() {
		let servers = [
			ServerReading {
				id: 1,
				name: "Survival \"main\"".into(),
				running: true,
				cpu_percent: 12.5,
				memory_bytes: 2048,
				memory_limit_bytes: 4096,
				players_online: Some(3),
				players_max: Some(20),
				tps: Some(19.5),
				mspt: None,
			},
			ServerReading { id: 2, name: "Creative".into(), memory_limit_bytes: 1024, ..ServerReading::default() },
		];
		let text = exposition(&servers).expect("encode");
		assert!(text.contains(r#"obsidian_server_up{server_id="1",server="Survival \"main\""} 1.0"#), "{text}");
		assert!(text.contains(r#"obsidian_server_up{server_id="2",server="Creative"} 0.0"#), "{text}");
		assert!(text.contains(r#"obsidian_server_tps{server_id="1",server="Survival \"main\""} 19.5"#), "{text}");
		assert!(text.contains(r#"obsidian_server_memory_limit_bytes{server_id="2",server="Creative"} 1024.0"#), "{text}");
		assert!(!text.contains(r#"obsidian_server_cpu_percent{server_id="2""#), "{text}");
		assert!(!text.contains("obsidian_server_mspt{"), "{text}");
		assert!(text.ends_with("# EOF\n"));
	}
}
