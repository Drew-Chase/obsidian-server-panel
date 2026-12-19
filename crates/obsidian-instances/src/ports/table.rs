use std::borrow::Cow;
use std::collections::HashSet;

use obsidian_common::{InstanceId, Result};
use obsidian_maps::MapKind;
use obsidian_net::Protocol;
use sqlx::SqliteConnection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortUse {
	Game,
	Rcon,
	Map(MapKind),
	Panel,
	/// The port built-in HTTPS listens on, next to the plain panel port that redirects to it.
	PanelHttps,
	Sftp,
	/// The IPv6 port Bedrock Dedicated Server listens on next to its game port, over UDP.
	BedrockV6,
	/// A named port the server's owner reserved for a mod or plugin, by its row in `instance_ports`.
	Extra(i64),
}

impl PortUse {
	pub(crate) fn key(self) -> Cow<'static, str> {
		Cow::Borrowed(match self {
			Self::Game => "game",
			Self::Rcon => "rcon",
			Self::Map(MapKind::Bluemap) => "map:bluemap",
			Self::Map(MapKind::Dynmap) => "map:dynmap",
			Self::Map(MapKind::Squaremap) => "map:squaremap",
			Self::Map(MapKind::Pl3xmap) => "map:pl3xmap",
			Self::Panel => "panel",
			Self::PanelHttps => "panel-https",
			Self::Sftp => "sftp",
			Self::BedrockV6 => "bedrock-v6",
			Self::Extra(id) => return Cow::Owned(format!("{EXTRA_PREFIX}{id}")),
		})
	}

	pub(crate) fn parse(key: &str) -> Option<Self> {
		if let Some(id) = key.strip_prefix(EXTRA_PREFIX) {
			return id.parse().ok().map(Self::Extra);
		}
		[Self::Game, Self::Rcon, Self::Panel, Self::PanelHttps, Self::Sftp, Self::BedrockV6]
			.into_iter()
			.chain(MapKind::ALL.map(Self::Map))
			.find(|purpose| purpose.key() == key)
	}

	fn label(self) -> String {
		match self {
			Self::Game => "game port".into(),
			Self::Rcon => "RCON port".into(),
			Self::Map(kind) => format!("{} web server", kind.label()),
			Self::Panel => "panel".into(),
			Self::PanelHttps => "HTTPS port".into(),
			Self::Sftp => "SFTP server".into(),
			Self::BedrockV6 => "Bedrock IPv6 port".into(),
			Self::Extra(_) => "extra port".into(),
		}
	}
}

pub(crate) const EXTRA_PREFIX: &str = "extra:";

/// Every write to the table reads first; an immediate transaction takes the write lock up front, so a second
/// writer waits for it instead of failing to upgrade.
pub(crate) const BEGIN_WRITE: &str = "BEGIN IMMEDIATE";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Owner {
	pub instance: Option<InstanceId>,
	pub purpose: PortUse,
}

impl Owner {
	pub fn instance(id: InstanceId, purpose: PortUse) -> Self {
		Self { instance: Some(id), purpose }
	}

	pub fn system(purpose: PortUse) -> Self {
		Self { instance: None, purpose }
	}

	/// Names another server only as "another server", so a member never learns what servers they cannot see.
	pub fn describe(self, asking: Option<InstanceId>) -> String {
		match (self.instance, self.purpose) {
			(None, PortUse::Panel) => "the panel".into(),
			(None, purpose) => format!("the panel's {}", purpose.label()),
			(Some(id), purpose) if Some(id) == asking => format!("this server's {}", purpose.label()),
			(Some(_), PortUse::Game) => "another server".into(),
			(Some(_), purpose) => format!("another server's {}", purpose.label()),
		}
	}
}

pub(crate) async fn holder(conn: &mut SqliteConnection, port: u16, protocol: Protocol) -> Result<Option<Owner>> {
	let row: Option<(Option<i64>, String)> = sqlx::query_as("SELECT instance_id, purpose FROM port_allocations WHERE port = ? AND protocol = ?")
		.bind(i64::from(port))
		.bind(protocol.as_str())
		.fetch_optional(&mut *conn)
		.await?;
	Ok(row.and_then(|(instance, purpose)| PortUse::parse(&purpose).map(|purpose| Owner { instance, purpose })))
}

/// Moves `owner` to `port`. Returns the current holder instead when someone else has the port; run it inside a
/// transaction when the owner's previous port must survive that outcome. It reads before it writes, so that
/// transaction has to start with [`BEGIN_WRITE`] or two claims can deadlock on the lock upgrade.
pub(crate) async fn claim(conn: &mut SqliteConnection, owner: Owner, port: u16, protocol: Protocol) -> Result<std::result::Result<(), Owner>> {
	match holder(conn, port, protocol).await? {
		Some(current) if current == owner => return Ok(Ok(())),
		Some(current) => return Ok(Err(current)),
		None => {}
	}
	sqlx::query("DELETE FROM port_allocations WHERE instance_id IS ? AND purpose = ? AND protocol = ? AND port <> ?")
		.bind(owner.instance)
		.bind(owner.purpose.key().into_owned())
		.bind(protocol.as_str())
		.bind(i64::from(port))
		.execute(&mut *conn)
		.await?;
	let inserted = sqlx::query("INSERT OR IGNORE INTO port_allocations (port, protocol, instance_id, purpose) VALUES (?, ?, ?, ?)")
		.bind(i64::from(port))
		.bind(protocol.as_str())
		.bind(owner.instance)
		.bind(owner.purpose.key().into_owned())
		.execute(&mut *conn)
		.await?
		.rows_affected();
	if inserted == 1 {
		return Ok(Ok(()));
	}
	match holder(conn, port, protocol).await? {
		Some(current) if current != owner => Ok(Err(current)),
		_ => Ok(Ok(())),
	}
}

pub(crate) async fn release(conn: &mut SqliteConnection, owner: Owner) -> Result<()> {
	let held: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM port_allocations WHERE instance_id IS ? AND purpose = ?)")
		.bind(owner.instance)
		.bind(owner.purpose.key().into_owned())
		.fetch_one(&mut *conn)
		.await?;
	if !held {
		return Ok(());
	}
	sqlx::query("DELETE FROM port_allocations WHERE instance_id IS ? AND purpose = ?")
		.bind(owner.instance)
		.bind(owner.purpose.key().into_owned())
		.execute(&mut *conn)
		.await?;
	Ok(())
}

/// Every port held in `protocol`, including configured ports whose allocation is missing, so a pick never lands on
/// a port that a server will claim when it starts. Game and RCON ports are TCP.
pub(crate) async fn taken(conn: &mut SqliteConnection, protocol: Protocol) -> Result<HashSet<u16>> {
	let rows: Vec<i64> = sqlx::query_scalar(
		"SELECT port FROM port_allocations WHERE protocol = ? UNION SELECT port FROM instance_ports WHERE protocol = ? UNION \
		 SELECT port FROM instances WHERE ? = 'tcp' UNION SELECT rcon_port FROM instances WHERE ? = 'tcp' AND rcon_port IS NOT NULL",
	)
	.bind(protocol.as_str())
	.bind(protocol.as_str())
	.bind(protocol.as_str())
	.bind(protocol.as_str())
	.fetch_all(&mut *conn)
	.await?;
	Ok(rows.into_iter().filter_map(|port| u16::try_from(port).ok()).collect())
}
