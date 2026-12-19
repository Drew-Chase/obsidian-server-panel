use std::collections::{BTreeSet, HashSet};
use std::net::Ipv4Addr;

use ipnet::Ipv4Net;
use obsidian_hosting_api::{PortProtocol, PortPurpose, PublishedPort};
use sqlx::SqliteConnection;

use super::{Registry, RegistryError, Result};
use crate::ports::PortPool;

/// One published host port and the account holding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortLease {
	pub account_id: i64,
	pub port: PublishedPort,
}

impl Registry {
	/// The account's ports, SFTP first, then the rest in ascending order.
	pub async fn ports(&self, account_id: i64) -> Result<Vec<PublishedPort>> {
		let rows = sqlx::query_as::<_, (i64, String, String)>("SELECT port, purpose, protocol FROM published_ports WHERE account_id = ? ORDER BY purpose = 'extra', port")
			.bind(account_id)
			.fetch_all(&self.pool)
			.await?;
		rows.into_iter().map(|(port, purpose, protocol)| published(port, &purpose, &protocol)).collect()
	}

	pub async fn leases(&self) -> Result<Vec<PortLease>> {
		let rows = sqlx::query_as::<_, (i64, i64, String, String)>("SELECT account_id, port, purpose, protocol FROM published_ports ORDER BY port").fetch_all(&self.pool).await?;
		rows.into_iter().map(|(account_id, port, purpose, protocol)| Ok(PortLease { account_id, port: published(port, &purpose, &protocol)? })).collect()
	}
}

fn published(port: i64, purpose: &str, protocol: &str) -> Result<PublishedPort> {
	let port = u16::try_from(port).map_err(|_| RegistryError::Corrupt(format!("port {port}")))?;
	let purpose = match purpose {
		"sftp" => PortPurpose::Sftp,
		"extra" => PortPurpose::Extra,
		other => return Err(RegistryError::Corrupt(format!("port purpose \"{other}\""))),
	};
	let protocol = match protocol {
		"tcp" => PortProtocol::Tcp,
		"udp" => PortProtocol::Udp,
		"both" => PortProtocol::Both,
		other => return Err(RegistryError::Corrupt(format!("port protocol \"{other}\""))),
	};
	Ok(PublishedPort { port, protocol, purpose })
}

/// The lowest address of `subnet` that is neither its gateway nor used by another account.
pub(super) async fn free_ip(conn: &mut SqliteConnection, subnet: Ipv4Net, gateway: Ipv4Addr) -> Result<Ipv4Addr> {
	let used: HashSet<Ipv4Addr> = sqlx::query_scalar::<_, String>("SELECT container_ip FROM accounts")
		.fetch_all(&mut *conn)
		.await?
		.iter()
		.filter_map(|ip| ip.parse().ok())
		.collect();
	subnet.hosts().find(|ip| *ip != gateway && !used.contains(ip)).ok_or(RegistryError::SubnetExhausted)
}

pub(super) async fn allocate_ports(conn: &mut SqliteConnection, account_id: i64, purpose: &str, count: usize, pool: PortPool) -> Result<()> {
	if count == 0 {
		return Ok(());
	}
	let taken: BTreeSet<u16> = sqlx::query_scalar::<_, i64>("SELECT port FROM published_ports")
		.fetch_all(&mut *conn)
		.await?
		.into_iter()
		.filter_map(|port| u16::try_from(port).ok())
		.collect();
	let free = (pool.start..=pool.end).filter(|port| !taken.contains(port)).count();
	let ports = pool.pick(&taken, count).ok_or(RegistryError::PortsExhausted { free, wanted: count })?;
	for port in ports {
		sqlx::query("INSERT INTO published_ports (port, account_id, purpose, protocol) VALUES (?, ?, ?, 'both')")
			.bind(i64::from(port))
			.bind(account_id)
			.bind(purpose)
			.execute(&mut *conn)
			.await?;
	}
	Ok(())
}

pub(super) async fn resize_extras(conn: &mut SqliteConnection, account_id: i64, count: usize, pool: PortPool) -> Result<()> {
	let held: Vec<i64> = sqlx::query_scalar("SELECT port FROM published_ports WHERE account_id = ? AND purpose = 'extra' ORDER BY port").bind(account_id).fetch_all(&mut *conn).await?;
	if held.len() > count {
		for port in &held[count..] {
			sqlx::query("DELETE FROM published_ports WHERE port = ?").bind(port).execute(&mut *conn).await?;
		}
		return Ok(());
	}
	allocate_ports(conn, account_id, "extra", count - held.len(), pool).await
}
