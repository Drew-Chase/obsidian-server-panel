//! Every port the panel hands out lives in `port_allocations`, whose primary key makes one owner per port and
//! protocol: game, RCON and web map ports of each server, plus the panel and SFTP listeners. RCON ports sit in their
//! own range, which UPnP refuses to forward, and game and map ports stay out of it.

mod extra;
pub(crate) mod host;
mod maps;
mod moves;
mod overview;
mod range;
mod ranges;
mod reach;
pub(crate) mod table;

use std::collections::HashSet;

use obsidian_common::{CommonError, InstanceId, Result, UserId};
use obsidian_net::Protocol;
use obsidian_rcon::RCON_PORTS;
use sqlx::SqliteConnection;

use crate::manager::InstanceManager;
pub(crate) use table::{BEGIN_WRITE, Owner};
pub use extra::{ExtraPort, ExtraPortUpdate, NewExtraPort};
pub use moves::PortMove;
pub use overview::{PortOverview, UsedPort};
pub use range::{PortRange, parse_assignments};
pub(crate) use ranges::PortPins;
pub(crate) use reach::Reach;
pub use ranges::UserPortRange;
pub use table::PortUse;

const DEFAULT_PORT: u16 = 25565;

pub(crate) fn bindable_on(port: u16, protocol: Protocol) -> bool {
	host::free(port, protocol)
}
pub(crate) const ALLOCATION_ATTEMPTS: usize = 8;

pub(crate) fn validate(port: u16) -> Result<()> {
	if port == 0 {
		return Err(CommonError::Invalid("port must be between 1 and 65535".into()));
	}
	if RCON_PORTS.contains(&port) {
		return Err(CommonError::Invalid(format!("ports {} to {} are reserved for RCON", RCON_PORTS.start(), RCON_PORTS.end())));
	}
	Ok(())
}

pub(crate) fn conflict(port: u16, holder: Owner, asking: Option<InstanceId>) -> CommonError {
	CommonError::Conflict(format!("port {port} is already used by {}", holder.describe(asking)))
}

/// Allocates a new server's game and RCON ports inside the transaction that inserts it. A Bedrock server has no RCON
/// port and holds its game port over UDP too. Returns the port someone else holds, so the caller can roll back and pick
/// again.
pub(crate) async fn claim_new(
	conn: &mut SqliteConnection,
	id: InstanceId,
	port: u16,
	rcon_port: Option<u16>,
	udp_game: bool,
) -> Result<std::result::Result<(), (u16, Owner)>> {
	let mut wanted = vec![(PortUse::Game, port, Protocol::Tcp)];
	wanted.extend(rcon_port.map(|rcon| (PortUse::Rcon, rcon, Protocol::Tcp)));
	if udp_game {
		wanted.push((PortUse::Game, port, Protocol::Udp));
	}
	for (purpose, port, protocol) in wanted {
		if let Err(holder) = table::claim(conn, Owner::instance(id, purpose), port, protocol).await? {
			return Ok(Err((port, holder)));
		}
	}
	Ok(Ok(()))
}

/// A Bedrock server holds its game port over UDP too.
pub(crate) async fn claim_game(conn: &mut SqliteConnection, id: InstanceId, port: u16, udp: bool) -> Result<()> {
	let protocols: &[Protocol] = if udp { &[Protocol::Tcp, Protocol::Udp] } else { &[Protocol::Tcp] };
	for protocol in protocols {
		table::claim(conn, Owner::instance(id, PortUse::Game), port, *protocol)
			.await?
			.map_err(|holder| conflict(port, holder, Some(id)))?;
	}
	Ok(())
}

fn free_ports<'a>(candidates: impl IntoIterator<Item = u16> + 'a, taken: &'a HashSet<u16>) -> impl Iterator<Item = u16> + 'a {
	free_ports_on(candidates, taken, Protocol::Tcp)
}

fn free_ports_on<'a>(
	candidates: impl IntoIterator<Item = u16> + 'a,
	taken: &'a HashSet<u16>,
	protocol: Protocol,
) -> impl Iterator<Item = u16> + 'a {
	candidates
		.into_iter()
		.filter(move |port| !taken.contains(port) && host::free(*port, protocol))
}

impl InstanceManager {
	/// Checks a port someone typed in: outside the RCON range, not allocated to anyone but `owner`, and free on the
	/// host unless `owner` already holds it, since its own running server may be the one listening.
	pub(crate) async fn check_requested_port(&self, port: u16, owner: Option<Owner>) -> Result<()> {
		self.check_requested_port_on(port, Protocol::Tcp, owner, true).await
	}

	pub(crate) async fn check_requested_port_on(&self, port: u16, protocol: Protocol, owner: Option<Owner>, on_host: bool) -> Result<()> {
		validate(port)?;
		let mut conn = self.db.pool().acquire().await?;
		match table::holder(&mut conn, port, protocol).await? {
			Some(holder) if Some(holder) == owner => Ok(()),
			Some(holder) => Err(conflict(port, holder, owner.and_then(|owner| owner.instance))),
			None if on_host => host::check(port, protocol),
			None => Ok(()),
		}
	}

	/// The first free port a new server or map of `owner` may use: inside their range, or outside everyone's.
	pub async fn next_free_port(&self, owner: UserId) -> Result<u16> {
		let ranges = self.port_ranges().await?;
		let taken = table::taken(&mut *self.db.pool().acquire().await?, Protocol::Tcp).await?;
		free_ports(self.port_candidates(&ranges, owner, Reach::Routed, Protocol::Tcp), &taken).next().ok_or_else(|| {
			CommonError::Conflict(match ranges::own(&ranges, owner) {
				Some(own) => format!("every port in the range {} is taken", own.range),
				None => "no free server ports are left".into(),
			})
		})
	}

	/// Like [`Self::next_free_port`] for `protocol`. Ports free in both protocols come first, so a pick rarely shares its
	/// number with a port of the other protocol.
	pub(crate) async fn next_free_port_on(&self, owner: UserId, protocol: Protocol, reach: Reach) -> Result<u16> {
		let ranges = self.port_ranges().await?;
		let mut conn = self.db.pool().acquire().await?;
		let taken = table::taken(&mut conn, protocol).await?;
		let mut either = table::taken(&mut conn, Protocol::Tcp).await?;
		either.extend(table::taken(&mut conn, Protocol::Udp).await?);
		free_ports_on(self.port_candidates(&ranges, owner, reach, protocol), &either, protocol)
			.next()
			.or_else(|| free_ports_on(self.port_candidates(&ranges, owner, reach, protocol), &taken, protocol).next())
			.ok_or_else(|| {
				if self.is_hosted() && reach == Reach::Direct {
					return CommonError::Conflict(format!("every published {} port is taken", protocol.label()));
				}
				CommonError::Conflict(match ranges::own(&ranges, owner) {
					Some(own) => format!("every {} port in the range {} is taken", protocol.label(), own.range),
					None => format!("no free {} ports are left", protocol.label()),
				})
			})
	}

	pub(crate) async fn next_rcon_port(&self) -> Result<u16> {
		let taken = table::taken(&mut *self.db.pool().acquire().await?, Protocol::Tcp).await?;
		free_ports(RCON_PORTS, &taken)
			.next()
			.ok_or_else(|| CommonError::Conflict("no free RCON ports are left".into()))
	}

	/// Moves `owner` to `port` in one transaction, so a refused move keeps the port it had.
	pub(crate) async fn claim_port(&self, owner: Owner, port: u16) -> Result<()> {
		if table::holder(&mut *self.db.pool().acquire().await?, port, Protocol::Tcp).await? == Some(owner) {
			return Ok(());
		}
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		table::claim(&mut tx, owner, port, Protocol::Tcp)
			.await?
			.map_err(|holder| conflict(port, holder, owner.instance))?;
		tx.commit().await?;
		Ok(())
	}

	/// Refuses to launch a server whose game port another owner holds, which only happens when the panel or SFTP
	/// listener moved onto it or two servers were given the same port before the allocation table existed. A port
	/// outside the owner's range is refused too: it is left there only when a pinned range had no room at boot.
	pub(crate) async fn ensure_game_port(&self, id: InstanceId, owner: UserId, port: u16) -> Result<()> {
		if let Some(own) = self.port_range(owner).await?
			&& !own.range.contains(port)
		{
			return Err(CommonError::Conflict(format!(
				"port {port} is outside the port range {} of this server's owner; give this server a port in that range in its settings",
				own.range
			)));
		}
		let mut conn = self.db.pool().acquire().await?;
		match table::claim(&mut conn, Owner::instance(id, PortUse::Game), port, Protocol::Tcp).await? {
			Ok(()) => Ok(()),
			Err(holder) => Err(CommonError::Conflict(format!(
				"port {port} is also assigned to {}; give this server another port in its settings",
				holder.describe(Some(id))
			))),
		}
	}

	/// Gives an instance its RCON port the first time it starts, or a new one when another owner took it. The
	/// allocation is stored, so later starts reuse it.
	pub(crate) async fn ensure_rcon_port(&self, id: InstanceId) -> Result<u16> {
		let owner = Owner::instance(id, PortUse::Rcon);
		if let Some(port) = self.get(id).await?.rcon_port
			&& table::claim(&mut *self.db.pool().acquire().await?, owner, port, Protocol::Tcp).await?.is_ok()
		{
			return Ok(port);
		}
		for _ in 0..ALLOCATION_ATTEMPTS {
			let port = self.next_rcon_port().await?;
			let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
			if table::claim(&mut tx, owner, port, Protocol::Tcp).await?.is_err() {
				continue;
			}
			sqlx::query("UPDATE instances SET rcon_port = ? WHERE id = ?")
				.bind(i64::from(port))
				.bind(id)
				.execute(&mut *tx)
				.await?;
			tx.commit().await?;
			return Ok(port);
		}
		Err(CommonError::Conflict("no free RCON port could be reserved".into()))
	}

	/// Records the panel's own listeners. They win over any server allocated the same port, since they bind first.
	pub async fn reserve_system_ports(&self, ports: &[(PortUse, u16)]) -> Result<()> {
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		sqlx::query("DELETE FROM port_allocations WHERE instance_id IS NULL").execute(&mut *tx).await?;
		for &(purpose, port) in ports.iter().filter(|(_, port)| *port != 0) {
			if let Some(Owner { instance: Some(instance), purpose: held }) = table::holder(&mut tx, port, Protocol::Tcp).await? {
				tracing::warn!(instance, port, purpose = %held.key(), "a server holds a port the panel listens on; it cannot start until it is moved");
				table::release(&mut tx, Owner::instance(instance, held)).await?;
			}
			if let Err(holder) = table::claim(&mut tx, Owner::system(purpose), port, Protocol::Tcp).await? {
				return Err(conflict(port, holder, None));
			}
		}
		tx.commit().await?;
		Ok(())
	}

	/// Brings the table in line with what the servers are configured to use, and logs every clash it finds.
	pub async fn reconcile_ports(&self) {
		let rows: Vec<(InstanceId, i64, Option<i64>)> = match sqlx::query_as("SELECT id, port, rcon_port FROM instances ORDER BY id")
			.fetch_all(self.db.pool())
			.await
		{
			Ok(rows) => rows,
			Err(error) => return tracing::warn!(%error, "could not read the server ports"),
		};
		for (id, port, rcon_port) in rows {
			let wanted = [(PortUse::Game, Some(port)), (PortUse::Rcon, rcon_port)];
			for (purpose, port) in wanted.into_iter().filter_map(|(purpose, port)| Some((purpose, u16::try_from(port?).ok()?))) {
				if let Err(error) = self.claim_port(Owner::instance(id, purpose), port).await {
					tracing::warn!(%error, instance = id, port, purpose = %purpose.key(), "port clash");
				}
			}
			match self.maps(id).await {
				Ok(maps) => {
					for clash in maps.iter().filter_map(|map| map.port_conflict.as_deref()) {
						tracing::warn!(instance = id, clash, "web map port clash");
					}
				}
				Err(error) => tracing::warn!(%error, instance = id, "could not record the web map ports"),
			}
		}
		self.reconcile_extra_ports().await;
	}
}
