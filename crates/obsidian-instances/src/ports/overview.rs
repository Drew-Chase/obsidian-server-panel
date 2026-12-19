use obsidian_common::{InstanceId, Result, UserId};
use obsidian_net::Protocol;
use serde::Serialize;
use utoipa::ToSchema;

use super::range::PortRange;
use super::ranges::own;
use super::table;
use crate::manager::InstanceManager;

const FREE_LISTED: usize = 64;

type AllocationRow = (i64, String, String, Option<InstanceId>, Option<String>, Option<UserId>, Option<String>);

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct UsedPort {
	pub port: u16,
	/// `tcp` or `udp`.
	pub protocol: String,
	/// `game`, `map:<kind>`, `extra:<id>`, `panel` or `sftp`.
	pub purpose: String,
	/// The name of an extra port, hidden with the server.
	pub name: Option<String>,
	/// None for the panel's own listeners and for servers the viewer cannot see.
	pub instance_id: Option<InstanceId>,
	pub instance_name: Option<String>,
	/// Whether the server belongs to the user the overview is about.
	pub owned: bool,
	/// False for a port of the user's own servers that lies outside their range.
	pub in_range: bool,
}

/// One user's ports: their range, what holds ports in it, and what is still free.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PortOverview {
	pub range: Option<PortRange>,
	/// Set by `OBSIDIAN_PORT_RANGES`, so it cannot be changed in the panel.
	pub pinned: bool,
	/// Ports held inside the range, plus the ports of the user's own servers wherever they are.
	pub used: Vec<UsedPort>,
	/// The first free ports of the range that are also free on the host. Empty without a range.
	pub free: Vec<u16>,
	/// How many ports of the range no one holds. None without a range.
	pub free_count: Option<usize>,
	/// The port a new server of this user would get.
	pub next_free: Option<u16>,
}

impl PortOverview {
	/// Hides which server holds a port wherever `visible` says the viewer may not know.
	pub fn hide_servers(mut self, visible: impl Fn(&UsedPort) -> bool) -> Self {
		for used in self.used.iter_mut().filter(|used| used.instance_id.is_some()) {
			if !visible(used) {
				used.instance_id = None;
				used.instance_name = None;
				used.name = None;
			}
		}
		self
	}
}

impl InstanceManager {
	pub async fn port_overview(&self, user: UserId) -> Result<PortOverview> {
		let ranges = self.port_ranges().await?;
		let own = own(&ranges, user);
		let range = own.map(|own| own.range);
		let (start, end) = range.map_or((1, 0), |range| (range.start, range.end));
		let rows: Vec<AllocationRow> = sqlx::query_as(
			"SELECT a.port, a.protocol, a.purpose, a.instance_id, i.name, i.owner_id, p.name FROM port_allocations a \
			 LEFT JOIN instances i ON i.id = a.instance_id \
			 LEFT JOIN instance_ports p ON a.purpose = 'extra:' || p.id AND p.instance_id = a.instance_id \
			 WHERE a.port BETWEEN ? AND ? OR (i.owner_id = ? AND a.purpose <> 'rcon') ORDER BY a.port, a.protocol",
		)
		.bind(i64::from(start))
		.bind(i64::from(end))
		.bind(user)
		.fetch_all(self.db.pool())
		.await?;
		let used = rows
			.into_iter()
			.filter_map(|(port, protocol, purpose, instance_id, instance_name, owner, name)| {
				let port = u16::try_from(port).ok()?;
				Some(UsedPort {
					port,
					protocol,
					purpose,
					name,
					instance_id,
					instance_name,
					owned: owner == Some(user),
					in_range: range.is_none_or(|range| range.contains(port)),
				})
			})
			.collect();
		let (free, free_count) = match range {
			Some(range) => {
				let taken = table::taken(&mut *self.db.pool().acquire().await?, Protocol::Tcp).await?;
				let unheld: Vec<u16> = range.ports().filter(|port| !taken.contains(port)).collect();
				let free = super::free_ports(unheld.iter().copied(), &taken).take(FREE_LISTED).collect();
				(free, Some(unheld.len()))
			}
			None => (Vec::new(), None),
		};
		Ok(PortOverview {
			range,
			pinned: own.is_some_and(|own| own.pinned),
			used,
			free,
			free_count,
			next_free: self.next_free_port(user).await.ok(),
		})
	}
}
