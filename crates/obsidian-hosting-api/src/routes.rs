use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::slug::ServerSlug;

pub const MAX_ROUTES: usize = 512;
pub const MAX_ALIASES: usize = 16;

/// One server reachable at `{slug}.{account}.{domain}` and at each alias, all on port 25565.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct Route {
	pub slug: ServerSlug,
	/// Old slugs kept for 7 days after a rename.
	#[serde(default)]
	pub aliases: Vec<ServerSlug>,
	/// The port the server, or the panel's sleep listener, binds inside the account container.
	pub internal_port: u16,
	/// Send a PROXY protocol v2 header first. Only true when the panel configured the server to expect one.
	#[serde(default)]
	pub proxy_protocol: bool,
	/// The sleep listener holds the port and wakes the server on join.
	#[serde(default)]
	pub sleeping: bool,
}

/// The complete routing table of one account. Every push replaces the previous set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RouteSet {
	pub routes: Vec<Route>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RouteSetError {
	#[error("an account may have at most {MAX_ROUTES} routes")]
	TooManyRoutes,
	#[error("\"{0}\" has more than {MAX_ALIASES} aliases")]
	TooManyAliases(ServerSlug),
	#[error("\"{0}\" is used by more than one route")]
	DuplicateName(ServerSlug),
	#[error("\"{0}\" has no internal port")]
	NoPort(ServerSlug),
}

impl RouteSet {
	pub fn validate(&self) -> Result<(), RouteSetError> {
		if self.routes.len() > MAX_ROUTES {
			return Err(RouteSetError::TooManyRoutes);
		}
		let mut names = HashSet::new();
		for route in &self.routes {
			if route.internal_port == 0 {
				return Err(RouteSetError::NoPort(route.slug.clone()));
			}
			if route.aliases.len() > MAX_ALIASES {
				return Err(RouteSetError::TooManyAliases(route.slug.clone()));
			}
			for name in std::iter::once(&route.slug).chain(&route.aliases) {
				if !names.insert(name.as_str()) {
					return Err(RouteSetError::DuplicateName(name.clone()));
				}
			}
		}
		Ok(())
	}

	/// The route whose slug or alias is `server`.
	pub fn find(&self, server: &str) -> Option<&Route> {
		self.routes
			.iter()
			.find(|route| route.slug.as_str() == server || route.aliases.iter().any(|alias| alias.as_str() == server))
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RouteState {
	Routed,
	Asleep,
	NotRouted,
	/// A state added by a newer agent than this panel knows.
	#[serde(other)]
	Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RouteStatus {
	pub slug: ServerSlug,
	pub state: RouteState,
	/// Why the agent did not route it.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub reason: Option<String>,
}

/// The agent's answer to a route push and to a status request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct RouteStatusReport {
	pub routes: Vec<RouteStatus>,
}

impl RouteStatusReport {
	pub fn state_of(&self, slug: &str) -> RouteState {
		self.routes.iter().find(|status| status.slug.as_str() == slug).map_or(RouteState::NotRouted, |status| status.state)
	}
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
