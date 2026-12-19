use std::borrow::Cow;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use arc_swap::{ArcSwap, Guard};
use obsidian_hosting_api::{AccountSlug, CONTAINER_PANEL_PORT, Domain, RouteSet};

const MAX_HOST_LEN: usize = 253;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JavaBackend {
	pub addr: SocketAddr,
	/// Write a PROXY protocol v2 header before the replayed handshake.
	pub proxy_protocol: bool,
}

/// Every host name the edge answers for, keyed by the full lower-case name with no trailing dot.
#[derive(Debug, Default)]
pub struct RouteTable {
	java: HashMap<Box<str>, JavaBackend>,
	panels: HashMap<Box<str>, SocketAddr>,
}

impl RouteTable {
	pub fn builder() -> RouteTableBuilder {
		RouteTableBuilder::default()
	}

	pub fn java(&self, host: &str) -> Option<JavaBackend> {
		self.java.get(normalize(host)?.as_ref()).copied()
	}

	pub fn panel(&self, host: &str) -> Option<SocketAddr> {
		self.panels.get(normalize(host)?.as_ref()).copied()
	}

	pub fn java_hosts(&self) -> usize {
		self.java.len()
	}

	pub fn panel_hosts(&self) -> usize {
		self.panels.len()
	}
}

#[derive(Debug, Default)]
pub struct RouteTableBuilder {
	table: RouteTable,
}

impl RouteTableBuilder {
	/// Ignores a name that is not a valid host, so one bad entry never blocks the rest of the table.
	pub fn java(&mut self, host: &str, backend: JavaBackend) -> &mut Self {
		if let Some(host) = normalize(host) {
			self.table.java.insert(host.into(), backend);
		}
		self
	}

	pub fn panel(&mut self, host: &str, addr: SocketAddr) -> &mut Self {
		if let Some(host) = normalize(host) {
			self.table.panels.insert(host.into(), addr);
		}
		self
	}

	/// Adds an account's panel host and every server slug and alias in its `RouteSet`, all
	/// pointing at the account container's address.
	pub fn account(&mut self, domain: &Domain, account: &AccountSlug, ip: IpAddr, routes: &RouteSet) -> &mut Self {
		self.panel(&domain.panel_host(account), SocketAddr::new(ip, CONTAINER_PANEL_PORT));
		for route in &routes.routes {
			let backend = JavaBackend { addr: SocketAddr::new(ip, route.internal_port), proxy_protocol: route.proxy_protocol };
			for server in std::iter::once(&route.slug).chain(&route.aliases) {
				self.java(&domain.server_host(server, account), backend);
			}
		}
		self
	}

	pub fn build(self) -> RouteTable {
		self.table
	}
}

/// The live table. Each connection reads the table once, when it picks its backend, so a swap
/// never touches connections already running.
#[derive(Debug, Clone, Default)]
pub struct Routes(Arc<ArcSwap<RouteTable>>);

impl Routes {
	pub fn new(table: RouteTable) -> Self {
		Self(Arc::new(ArcSwap::from_pointee(table)))
	}

	pub fn store(&self, table: RouteTable) {
		self.0.store(Arc::new(table));
	}

	pub fn load(&self) -> Guard<Arc<RouteTable>> {
		self.0.load()
	}
}

/// Lower-cases the name and drops one trailing dot, borrowing when it is already in that form.
pub(crate) fn normalize(host: &str) -> Option<Cow<'_, str>> {
	let host = host.strip_suffix('.').unwrap_or(host);
	if host.is_empty() || host.len() > MAX_HOST_LEN {
		return None;
	}
	if host.bytes().any(|byte| byte.is_ascii_uppercase()) {
		Some(Cow::Owned(host.to_ascii_lowercase()))
	} else {
		Some(Cow::Borrowed(host))
	}
}

#[cfg(test)]
#[path = "table_tests.rs"]
mod tests;
