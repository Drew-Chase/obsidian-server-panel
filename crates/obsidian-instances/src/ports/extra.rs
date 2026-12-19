//! Named ports a server reserves for its mods and plugins, such as voice chat over UDP or Votifier over TCP. Each is
//! a row in `instance_ports` plus its allocation in `port_allocations`, written in one transaction. The panel cannot
//! edit the configs of those mods, so a port is never moved on its own; one that clashes or leaves the owner's range
//! is reported on the port and not forwarded.

use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_net::{Protocol, UpnpStatus};
use serde::{Deserialize, Serialize};
use sqlx::SqliteConnection;
use utoipa::ToSchema;

use super::table::{self, BEGIN_WRITE, Owner, PortUse};
use crate::manager::InstanceManager;
use crate::model::Instance;

const MAX_PER_SERVER: i64 = 20;
const NAME_MAX: usize = 40;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ExtraPort {
	pub id: i64,
	pub name: String,
	pub port: u16,
	pub protocol: Protocol,
	/// Forward the port with UPnP while the server runs.
	pub upnp: bool,
	/// Why the port is not forwarded and may not reach the server: another owner holds it, or it lies outside the
	/// port range of the server's owner.
	pub conflict: Option<String>,
	pub status: UpnpStatus,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewExtraPort {
	pub name: String,
	pub protocol: Protocol,
	/// None picks the first free port the server's owner may use.
	#[serde(default)]
	pub port: Option<u16>,
	/// Defaults to the server's own UPnP setting.
	#[serde(default)]
	pub upnp: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct ExtraPortUpdate {
	pub name: Option<String>,
	pub protocol: Option<Protocol>,
	pub port: Option<u16>,
	pub upnp: Option<bool>,
}

#[derive(Debug, Clone)]
pub(crate) struct Stored {
	pub id: i64,
	pub name: String,
	pub port: u16,
	pub protocol: Protocol,
	pub upnp: bool,
	pub conflict: Option<String>,
}

type Row = (i64, String, i64, String, bool);

fn stored((id, name, port, protocol, upnp): Row) -> Option<Stored> {
	Some(Stored { id, name, port: u16::try_from(port).ok()?, protocol: Protocol::parse(&protocol)?, upnp, conflict: None })
}

pub(crate) fn validate_name(name: &str) -> Result<String> {
	let name = name.trim();
	if name.is_empty() {
		return Err(CommonError::Invalid("give the port a name, such as Voice chat".into()));
	}
	if name.chars().count() > NAME_MAX {
		return Err(CommonError::Invalid(format!("port names are at most {NAME_MAX} characters")));
	}
	if name.chars().any(char::is_control) {
		return Err(CommonError::Invalid("port names cannot contain control characters".into()));
	}
	Ok(name.to_owned())
}

fn owner(id: InstanceId, port_id: i64) -> Owner {
	Owner::instance(id, PortUse::Extra(port_id))
}

async fn ensure_unique_name(conn: &mut SqliteConnection, id: InstanceId, name: &str, except: Option<i64>) -> Result<()> {
	let taken: bool =
		sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM instance_ports WHERE instance_id = ? AND name = ? COLLATE NOCASE AND id IS NOT ?)")
			.bind(id)
			.bind(name)
			.bind(except)
			.fetch_one(&mut *conn)
			.await?;
	if taken {
		return Err(CommonError::Conflict(format!("this server already has a port named {name}")));
	}
	Ok(())
}

impl InstanceManager {
	/// The server's extra ports with their allocation checked, as [`Self::extra_ports`] without the UPnP state.
	pub(crate) async fn stored_extra_ports(&self, id: InstanceId) -> Result<Vec<Stored>> {
		let instance = self.get(id).await?;
		let rows: Vec<Row> = sqlx::query_as("SELECT id, name, port, protocol, upnp FROM instance_ports WHERE instance_id = ? ORDER BY id")
			.bind(id)
			.fetch_all(self.db.pool())
			.await?;
		if rows.is_empty() {
			return Ok(Vec::new());
		}
		let range = self.port_range(instance.owner_id).await?.map(|own| own.range);
		let mut conn = self.db.pool().acquire().await?;
		let mut ports = Vec::with_capacity(rows.len());
		for mut port in rows.into_iter().filter_map(stored) {
			port.conflict = if let Err(CommonError::Invalid(reason)) = super::validate(port.port) {
				Some(format!("port {} cannot be used: {reason}", port.port))
			} else if let Err(holder) = table::claim(&mut conn, owner(id, port.id), port.port, port.protocol).await? {
				Some(format!("{} port {} is also used by {}", port.protocol.label(), port.port, holder.describe(Some(id))))
			} else if let Some(reason) = self.unreachable_extra_port(port.port, port.protocol) {
				Some(reason)
			} else {
				range
					.filter(|range| !range.contains(port.port))
					.map(|range| format!("port {} is outside the port range {range} of this server's owner", port.port))
			};
			ports.push(port);
		}
		Ok(ports)
	}

	pub async fn extra_ports(&self, id: InstanceId) -> Result<Vec<ExtraPort>> {
		let mut ports = Vec::new();
		for port in self.stored_extra_ports(id).await? {
			let status = self.extra_upnp_status(id, port.port, port.protocol).await?;
			ports.push(ExtraPort {
				id: port.id,
				name: port.name,
				port: port.port,
				protocol: port.protocol,
				upnp: port.upnp,
				conflict: port.conflict,
				status,
			});
		}
		Ok(ports)
	}

	pub async fn extra_port(&self, id: InstanceId, port_id: i64) -> Result<ExtraPort> {
		self.extra_ports(id)
			.await?
			.into_iter()
			.find(|port| port.id == port_id)
			.ok_or_else(|| CommonError::NotFound(format!("extra port {port_id}")))
	}

	/// Reserves a named port for the server. Without a port it gets the first free one the owner may use.
	pub async fn add_extra_port(&self, id: InstanceId, new: NewExtraPort) -> Result<ExtraPort> {
		self.refuse_upnp(new.upnp)?;
		let instance = self.get(id).await?;
		let name = validate_name(&new.name)?;
		let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM instance_ports WHERE instance_id = ?")
			.bind(id)
			.fetch_one(self.db.pool())
			.await?;
		if count >= MAX_PER_SERVER {
			return Err(CommonError::Conflict(format!("a server can have at most {MAX_PER_SERVER} extra ports")));
		}
		let upnp = new.upnp.unwrap_or(instance.upnp_enabled);
		let created = match new.port {
			Some(port) => {
				self.check_extra_port(&instance, port, new.protocol, None).await?;
				self.insert_extra_port(id, &name, port, new.protocol, upnp)
					.await?
					.map_err(|holder| super::conflict(port, holder, Some(id)))?
			}
			None => self.insert_free_extra_port(&instance, &name, new.protocol, upnp).await?,
		};
		self.sync_extra_upnp(id).await;
		self.extra_port(id, created).await
	}

	async fn insert_free_extra_port(&self, instance: &Instance, name: &str, protocol: Protocol, upnp: bool) -> Result<i64> {
		for _ in 0..super::ALLOCATION_ATTEMPTS {
			let port = self.next_free_port_on(instance.owner_id, protocol, super::Reach::Direct).await?;
			if protocol == Protocol::Tcp && port == instance.port {
				continue;
			}
			if let Ok(created) = self.insert_extra_port(instance.id, name, port, protocol, upnp).await? {
				return Ok(created);
			}
		}
		Err(CommonError::Conflict(format!("no free {} port could be reserved", protocol.label())))
	}

	async fn insert_extra_port(
		&self,
		id: InstanceId,
		name: &str,
		port: u16,
		protocol: Protocol,
		upnp: bool,
	) -> Result<std::result::Result<i64, Owner>> {
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		ensure_unique_name(&mut tx, id, name, None).await?;
		let created = sqlx::query("INSERT INTO instance_ports (instance_id, name, port, protocol, upnp) VALUES (?, ?, ?, ?, ?)")
			.bind(id)
			.bind(name)
			.bind(i64::from(port))
			.bind(protocol.as_str())
			.bind(upnp)
			.execute(&mut *tx)
			.await?
			.last_insert_rowid();
		if let Err(holder) = table::claim(&mut tx, owner(id, created), port, protocol).await? {
			return Ok(Err(holder));
		}
		tx.commit().await?;
		Ok(Ok(created))
	}

	/// Renames, moves or toggles forwarding of an extra port. A move is one transaction, so a refused one keeps the
	/// port it had.
	pub async fn update_extra_port(&self, id: InstanceId, port_id: i64, update: ExtraPortUpdate) -> Result<ExtraPort> {
		self.refuse_upnp(update.upnp)?;
		let instance = self.get(id).await?;
		let current = self
			.stored_extra_ports(id)
			.await?
			.into_iter()
			.find(|port| port.id == port_id)
			.ok_or_else(|| CommonError::NotFound(format!("extra port {port_id}")))?;
		let name = update.name.as_deref().map(validate_name).transpose()?.unwrap_or(current.name);
		let port = update.port.unwrap_or(current.port);
		let protocol = update.protocol.unwrap_or(current.protocol);
		let moved = port != current.port || protocol != current.protocol;
		if moved {
			self.check_extra_port(&instance, port, protocol, Some(owner(id, port_id))).await?;
		}
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		ensure_unique_name(&mut tx, id, &name, Some(port_id)).await?;
		if moved {
			table::release(&mut tx, owner(id, port_id)).await?;
			table::claim(&mut tx, owner(id, port_id), port, protocol)
				.await?
				.map_err(|holder| super::conflict(port, holder, Some(id)))?;
		}
		sqlx::query("UPDATE instance_ports SET name = ?, port = ?, protocol = ?, upnp = ? WHERE id = ? AND instance_id = ?")
			.bind(&name)
			.bind(i64::from(port))
			.bind(protocol.as_str())
			.bind(update.upnp.unwrap_or(current.upnp))
			.bind(port_id)
			.bind(id)
			.execute(&mut *tx)
			.await?;
		tx.commit().await?;
		self.sync_extra_upnp(id).await;
		self.extra_port(id, port_id).await
	}

	pub async fn remove_extra_port(&self, id: InstanceId, port_id: i64) -> Result<()> {
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		let removed = sqlx::query("DELETE FROM instance_ports WHERE id = ? AND instance_id = ?")
			.bind(port_id)
			.bind(id)
			.execute(&mut *tx)
			.await?
			.rows_affected();
		if removed == 0 {
			return Err(CommonError::NotFound(format!("extra port {port_id}")));
		}
		table::release(&mut tx, owner(id, port_id)).await?;
		tx.commit().await?;
		self.sync_extra_upnp(id).await;
		Ok(())
	}

	/// Refuses a port the server may not reserve. The host check is skipped while the server runs, since the mod that
	/// needs the port may be the program listening on it.
	async fn check_extra_port(&self, instance: &Instance, port: u16, protocol: Protocol, holder: Option<Owner>) -> Result<()> {
		super::validate(port)?;
		if protocol == Protocol::Tcp && port == instance.port {
			return Err(CommonError::Conflict(format!("port {port} is this server's game port")));
		}
		self.check_port_reach(instance.owner_id, port, protocol, super::Reach::Direct).await?;
		let on_host = !self.is_active_instance(instance.id);
		self.check_requested_port_on(port, protocol, holder, on_host).await
	}

	/// Claims the allocation of every extra port at boot, logging the ones another owner took.
	pub(crate) async fn reconcile_extra_ports(&self) {
		let rows: Vec<(InstanceId, i64, i64, String)> =
			match sqlx::query_as("SELECT instance_id, id, port, protocol FROM instance_ports ORDER BY id").fetch_all(self.db.pool()).await {
				Ok(rows) => rows,
				Err(error) => return tracing::warn!(%error, "could not read the extra ports"),
			};
		for (id, port_id, port, protocol) in rows {
			let (Ok(port), Some(protocol)) = (u16::try_from(port), Protocol::parse(&protocol)) else {
				continue;
			};
			let claimed = match self.db.pool().acquire().await {
				Ok(mut conn) => table::claim(&mut conn, owner(id, port_id), port, protocol).await,
				Err(error) => Err(error.into()),
			};
			match claimed {
				Ok(Ok(())) => {}
				Ok(Err(holder)) => tracing::warn!(instance = id, port, protocol = protocol.as_str(), holder = %holder.describe(Some(id)), "extra port clash"),
				Err(error) => tracing::warn!(%error, instance = id, port, "could not record an extra port"),
			}
		}
	}

	pub(crate) async fn extra_upnp_status(&self, id: InstanceId, port: u16, protocol: Protocol) -> Result<UpnpStatus> {
		let mapped = self.live().get(&id).is_some_and(|live| live.extra_upnp.iter().any(|lease| lease.0 == port && lease.1 == protocol));
		if !mapped {
			return Ok(UpnpStatus::unmapped());
		}
		self.upnp.status(port, protocol).await
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_are_trimmed_and_bounded() {
		assert_eq!(validate_name("  Voice chat ").expect("valid"), "Voice chat");
		assert!(validate_name("   ").is_err());
		assert!(validate_name(&"x".repeat(NAME_MAX + 1)).is_err());
		assert!(validate_name("bad\nname").is_err());
	}
}
