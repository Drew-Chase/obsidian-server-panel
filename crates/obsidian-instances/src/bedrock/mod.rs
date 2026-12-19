//! Bedrock Dedicated Server, a native program whose game port is UDP. Its IPv6 port is a second UDP allocation, and the
//! panel owns both port keys in `server.properties` the way `rcon_config` owns the RCON keys of Java servers.

mod players;
pub(crate) mod properties;
pub(crate) mod raknet;
mod saves;

pub(crate) use saves::RESUME as RESUME_SAVES;

use std::collections::BTreeMap;
use std::path::PathBuf;

use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_net::Protocol;

use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::ports::{ALLOCATION_ATTEMPTS, BEGIN_WRITE, Owner, PortUse, Reach, host, table};

pub(crate) const DEFAULT_PORT: u16 = 19132;
pub(crate) const READY_LINE: &str = "Server started.";
pub(crate) const PORT_KEY: &str = "server-port";
const V6_KEY: &str = "server-portv6";
/// LAN visibility binds 19132 and 19133 whatever the configured ports are, so it is turned off on any other port.
const LAN_KEY: &str = "enable-lan-visibility";
const MANAGED_KEYS: [&str; 2] = [PORT_KEY, V6_KEY];

/// The program Bedrock Dedicated Server needs next to it: its shared libraries sit in the server folder.
pub(crate) fn launch_env(directory: &std::path::Path) -> BTreeMap<String, String> {
	if cfg!(target_os = "linux") {
		BTreeMap::from([("LD_LIBRARY_PATH".to_owned(), directory.to_string_lossy().into_owned())])
	} else {
		BTreeMap::new()
	}
}

/// Only Bedrock servers start a native program, and only one that sits directly in their own folder.
pub(crate) fn program_path(instance: &Instance, program: &str) -> Result<PathBuf> {
	let plain = !program.is_empty() && !program.contains(['/', '\\']) && program != ".." && program != ".";
	if !instance.loader.is_bedrock() || !plain {
		return Err(CommonError::Invalid(format!("launch.json names a program the server cannot start: {program}")));
	}
	Ok(instance.directory.join(program))
}

pub(crate) fn managed_changes(port: u16, v6_port: u16) -> Vec<(&'static str, String)> {
	let mut changes = vec![(PORT_KEY, port.to_string()), (V6_KEY, v6_port.to_string())];
	if port != DEFAULT_PORT {
		changes.push((LAN_KEY, "false".to_owned()));
	}
	changes
}

/// Takes the panel's port keys from `stored`, so a save from the Properties tab cannot change them.
pub(crate) fn keep_stored(requested: &mut BTreeMap<String, String>, stored: &BTreeMap<String, String>) {
	for key in MANAGED_KEYS {
		match stored.get(key) {
			Some(value) => requested.insert(key.into(), value.clone()),
			None => requested.remove(key),
		};
	}
}

pub(crate) fn udp_conflict(port: u16, holder: Owner, asking: InstanceId) -> CommonError {
	CommonError::Conflict(format!("UDP port {port} is also used by {}; give this server another port in its settings", holder.describe(Some(asking))))
}

impl InstanceManager {
	/// Claims the game port over UDP as well, and the IPv6 port the server needs beside it. The IPv6 port is kept in
	/// `port_allocations`, so later starts reuse it.
	pub(crate) async fn ensure_bedrock_ports(&self, instance: &Instance) -> Result<u16> {
		let id = instance.id;
		let mut conn = self.db.pool().acquire().await?;
		table::claim(&mut conn, Owner::instance(id, PortUse::Game), instance.port, Protocol::Udp)
			.await?
			.map_err(|holder| udp_conflict(instance.port, holder, id))?;
		let stored: Option<i64> = sqlx::query_scalar(
			"SELECT port FROM port_allocations WHERE instance_id = ? AND purpose = ? AND protocol = 'udp'",
		)
		.bind(id)
		.bind(PortUse::BedrockV6.key().into_owned())
		.fetch_optional(&mut *conn)
		.await?;
		drop(conn);
		if let Some(port) = stored.and_then(|port| u16::try_from(port).ok()).filter(|port| *port != instance.port) {
			return Ok(port);
		}
		let owner = Owner::instance(id, PortUse::BedrockV6);
		let published = |port: u16| self.hosting().is_some_and(|hosting| hosting.is_published(port));
		let beside = instance.port.checked_add(1).filter(|port| !published(*port) && host::free(*port, Protocol::Udp));
		for attempt in 0..ALLOCATION_ATTEMPTS {
			let port = match beside.filter(|_| attempt == 0) {
				Some(port) => port,
				None => self.next_free_port_on(instance.owner_id, Protocol::Udp, Reach::Routed).await?,
			};
			if port == instance.port {
				continue;
			}
			let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
			if table::claim(&mut tx, owner, port, Protocol::Udp).await?.is_ok() {
				tx.commit().await?;
				return Ok(port);
			}
		}
		Err(CommonError::Conflict("no free UDP port is left for the server's IPv6 listener".into()))
	}

	pub(crate) async fn write_bedrock_properties(&self, instance: &Instance) -> Result<()> {
		let v6_port = self.ensure_bedrock_ports(instance).await?;
		properties::update(&instance.directory, &managed_changes(instance.port, v6_port)).await
	}

	/// Saves the Properties tab. A new `server-port` moves the server like the port setting does; the IPv6 port stays
	/// the panel's.
	pub(crate) async fn set_bedrock_properties(&self, id: InstanceId, mut wanted: BTreeMap<String, String>) -> Result<()> {
		if let Some(key) = wanted.keys().find(|key| key.is_empty() || key.contains(['=', '\n', '\r', '#']) || key.trim() != key.as_str()) {
			return Err(CommonError::Invalid(format!("'{key}' is not a valid property name")));
		}
		let instance = self.get(id).await?;
		let requested = wanted.get(PORT_KEY).and_then(|value| value.trim().parse::<u16>().ok());
		if let Some(port) = requested.filter(|port| *port != instance.port) {
			self.update(id, crate::model::UpdateInstance { port: Some(port), ..Default::default() }).await?;
		}
		let instance = self.get(id).await?;
		let stored = properties::read(&instance.directory).await?;
		keep_stored(&mut wanted, &stored);
		properties::write(&instance.directory, &wanted).await?;
		self.write_bedrock_properties(&instance).await
	}

	/// The first free port for a new Bedrock server: 19132 when the owner may use it, otherwise one free in both protocols.
	pub(crate) async fn next_bedrock_port(&self, owner: obsidian_common::UserId) -> Result<u16> {
		let default_allowed = self.check_port_reach(owner, DEFAULT_PORT, Protocol::Udp, Reach::Direct).await.is_ok()
			&& self.check_requested_port_on(DEFAULT_PORT, Protocol::Udp, None, true).await.is_ok()
			&& self.check_requested_port(DEFAULT_PORT, None).await.is_ok();
		if default_allowed {
			return Ok(DEFAULT_PORT);
		}
		self.next_free_port_on(owner, Protocol::Udp, Reach::Direct).await
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn lan_visibility_is_turned_off_away_from_the_default_port() {
		let default = managed_changes(DEFAULT_PORT, 19133);
		assert_eq!(default, [(PORT_KEY, "19132".to_owned()), (V6_KEY, "19133".to_owned())]);
		let moved = managed_changes(19140, 19141);
		assert!(moved.contains(&(LAN_KEY, "false".to_owned())));
	}

	#[test]
	fn the_properties_tab_cannot_move_the_ports() {
		let stored = BTreeMap::from([(PORT_KEY.to_owned(), "19132".to_owned()), (V6_KEY.to_owned(), "19133".to_owned())]);
		let mut requested = BTreeMap::from([(PORT_KEY.to_owned(), "1".to_owned()), ("gamemode".to_owned(), "creative".to_owned())]);
		keep_stored(&mut requested, &stored);
		assert_eq!(requested[PORT_KEY], "19132");
		assert_eq!(requested[V6_KEY], "19133");
		assert_eq!(requested["gamemode"], "creative");
	}
}
