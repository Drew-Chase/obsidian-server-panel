//! The contract between the `obsidian-host` agent and the panels it hosts. Types here cross a
//! version boundary, because account containers can run an older panel than the agent: new
//! fields must be optional, and enums the panel reads keep an `Unknown` fallback.

mod account;
mod domain;
pub mod env;
pub mod paths;
mod reserved;
mod routes;
mod slug;

pub use account::{
	AccountInfo, AccountLimits, AccountSpec, AdminSpec, LimitsError, MAX_PUBLISHED_PORTS, PortListError, PortProtocol,
	PortPurpose, PublishedPort, Tier, format_port_list, parse_port_list,
};
pub use domain::{Domain, DomainError, HostTarget, MAX_DOMAIN_LEN};
pub use reserved::{ACCOUNT_RESERVED, SERVER_RESERVED};
pub use routes::{MAX_ALIASES, MAX_ROUTES, Route, RouteSet, RouteSetError, RouteState, RouteStatus, RouteStatusReport};
pub use slug::{AccountSlug, CONTAINER_PREFIX, MAX_ACCOUNT_SLUG_LEN, MAX_SLUG_LEN, ServerSlug, SlugError};

pub const JAVA_PORT: u16 = 25565;
pub const HTTPS_PORT: u16 = 443;
pub const CONTAINER_PANEL_PORT: u16 = 1421;
pub const HOSTING_NETWORK: &str = "obsidian-hosting";

/// The account container's name. Routers connect by container IP, because the agent runs on the host network.
pub fn container_name(account: &AccountSlug) -> String {
	format!("{CONTAINER_PREFIX}{account}")
}

#[cfg(test)]
mod tests;
