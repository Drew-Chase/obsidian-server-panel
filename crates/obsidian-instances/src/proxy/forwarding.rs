//! Which player-info forwarding a proxy can use. Every linked server must understand the mode, or players are turned
//! away, so the proxy takes the strongest mode all of its servers support.

use obsidian_common::Loader;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Forwarding {
	/// Velocity's signed forwarding. Paper 1.13+ and Fabric with FabricProxy-Lite understand it.
	Modern,
	/// BungeeCord's IP forwarding, read by Spigot and its forks.
	Legacy,
	/// No forwarding: servers see every player as offline and from 127.0.0.1.
	None,
}

impl Forwarding {
	pub(crate) fn velocity_name(self) -> &'static str {
		match self {
			Self::Modern => "MODERN",
			Self::Legacy => "LEGACY",
			Self::None => "NONE",
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, ToSchema)]
pub struct ForwardingSupport {
	pub modern: bool,
	pub legacy: bool,
}

pub(crate) fn support(loader: Loader, mc_version: &str, has_fabric_proxy: bool) -> ForwardingSupport {
	match loader {
		Loader::Paper | Loader::Purpur | Loader::Folia => {
			ForwardingSupport { modern: at_least(mc_version, &[1, 13]), legacy: true }
		}
		Loader::Spigot => ForwardingSupport { modern: false, legacy: true },
		Loader::Fabric | Loader::Quilt => ForwardingSupport { modern: has_fabric_proxy, legacy: false },
		_ => ForwardingSupport::default(),
	}
}

pub(crate) fn choose(proxy: Loader, servers: &[ForwardingSupport]) -> Forwarding {
	let all = |test: fn(&ForwardingSupport) -> bool| !servers.is_empty() && servers.iter().all(test);
	if proxy == Loader::Velocity && all(|server| server.modern) {
		Forwarding::Modern
	} else if all(|server| server.legacy) {
		Forwarding::Legacy
	} else {
		Forwarding::None
	}
}

/// Paper moved its settings from `paper.yml` to `config/paper-global.yml` in 1.19.
pub(crate) fn uses_paper_global(mc_version: &str) -> bool {
	at_least(mc_version, &[1, 19])
}

fn at_least(version: &str, minimum: &[u64]) -> bool {
	let parts: Vec<u64> =
		version.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty()).filter_map(|part| part.parse().ok()).collect();
	parts.as_slice() >= minimum
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn velocity_uses_modern_forwarding_when_every_server_supports_it() {
		let paper = support(Loader::Paper, "1.21.4", false);
		let fabric = support(Loader::Fabric, "1.21.4", true);
		assert_eq!(choose(Loader::Velocity, &[paper, fabric]), Forwarding::Modern);
	}

	#[test]
	fn one_spigot_server_drops_velocity_to_legacy() {
		let servers = [support(Loader::Paper, "1.21.4", false), support(Loader::Spigot, "1.21.4", false)];
		assert_eq!(choose(Loader::Velocity, &servers), Forwarding::Legacy);
	}

	#[test]
	fn bungeecord_never_uses_modern_forwarding() {
		assert_eq!(choose(Loader::BungeeCord, &[support(Loader::Paper, "1.21.4", false)]), Forwarding::Legacy);
		assert_eq!(choose(Loader::Waterfall, &[support(Loader::Fabric, "1.21.4", true)]), Forwarding::None);
	}

	#[test]
	fn vanilla_or_no_servers_mean_no_forwarding() {
		assert_eq!(choose(Loader::Velocity, &[]), Forwarding::None);
		let servers = [support(Loader::Paper, "1.21.4", false), support(Loader::Vanilla, "1.21.4", false)];
		assert_eq!(choose(Loader::Velocity, &servers), Forwarding::None);
	}

	#[test]
	fn paper_before_1_13_has_no_modern_forwarding() {
		assert!(!support(Loader::Paper, "1.12.2", false).modern);
		assert!(support(Loader::Paper, "1.13", false).modern);
		assert!(support(Loader::Folia, "26.1.2", false).modern);
		assert!(!support(Loader::Fabric, "1.21.4", false).modern);
	}

	#[test]
	fn paper_global_config_starts_at_1_19() {
		assert!(!uses_paper_global("1.18.2"));
		assert!(uses_paper_global("1.19"));
		assert!(uses_paper_global("26.1"));
	}
}
