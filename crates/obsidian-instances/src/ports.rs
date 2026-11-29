//! Game, RCON and map ports. RCON ports sit in their own range, which UPnP refuses to forward, and game ports stay out of
//! that range so a forwarded port can never be an RCON one.

use std::collections::HashSet;
use std::net::TcpListener;

use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_rcon::RCON_PORTS;

use crate::manager::InstanceManager;

const DEFAULT_PORT: u16 = 25565;

fn bindable(port: u16) -> bool {
	TcpListener::bind(("0.0.0.0", port)).is_ok()
}

fn reserved(port: u16) -> Option<CommonError> {
	RCON_PORTS
		.contains(&port)
		.then(|| CommonError::Invalid(format!("ports {} to {} are reserved for RCON", RCON_PORTS.start(), RCON_PORTS.end())))
}

impl InstanceManager {
	pub(crate) async fn ensure_port_free(&self, port: u16, exclude: Option<InstanceId>) -> Result<()> {
		if port == 0 {
			return Err(CommonError::Invalid("port must be between 1 and 65535".into()));
		}
		if let Some(error) = reserved(port) {
			return Err(error);
		}
		let taken: Option<i64> = sqlx::query_scalar("SELECT id FROM instances WHERE port = ? AND id <> ?")
			.bind(i64::from(port))
			.bind(exclude.unwrap_or(-1))
			.fetch_optional(self.db.pool())
			.await?;
		match taken {
			Some(_) => Err(CommonError::Conflict(format!("port {port} is already used by another server"))),
			None => Ok(()),
		}
	}

	pub async fn ensure_map_port_free(&self, port: u16, instance: InstanceId) -> Result<()> {
		if let Some(error) = reserved(port) {
			return Err(error);
		}
		let taken: Option<i64> = sqlx::query_scalar("SELECT id FROM instances WHERE port = ? AND id <> ?")
			.bind(i64::from(port))
			.bind(instance)
			.fetch_optional(self.db.pool())
			.await?;
		match taken {
			Some(_) => Err(CommonError::Conflict(format!("port {port} is already used by another server"))),
			None => Ok(()),
		}
	}

	pub async fn next_free_port(&self) -> Result<u16> {
		let used = self.used_ports().await?;
		(DEFAULT_PORT..=u16::MAX)
			.filter(|port| !RCON_PORTS.contains(port))
			.find(|port| !used.contains(port))
			.ok_or_else(|| CommonError::Conflict("no free server ports are left".into()))
	}

	pub(crate) async fn next_rcon_port(&self) -> Result<u16> {
		let used = self.used_ports().await?;
		RCON_PORTS
			.clone()
			.find(|port| !used.contains(port) && bindable(*port))
			.ok_or_else(|| CommonError::Conflict("no free RCON ports are left".into()))
	}

	/// Gives an instance its RCON port the first time it starts. The allocation is stored, so later starts reuse it.
	pub(crate) async fn ensure_rcon_port(&self, id: InstanceId) -> Result<u16> {
		if let Some(port) = self.get(id).await?.rcon_port {
			return Ok(port);
		}
		let port = self.next_rcon_port().await?;
		sqlx::query("UPDATE instances SET rcon_port = ? WHERE id = ? AND rcon_port IS NULL")
			.bind(i64::from(port))
			.bind(id)
			.execute(self.db.pool())
			.await?;
		self.get(id)
			.await?
			.rcon_port
			.ok_or_else(|| CommonError::Other(format!("instance {id} has no RCON port")))
	}

	async fn used_ports(&self) -> Result<HashSet<u16>> {
		let rows: Vec<i64> = sqlx::query_scalar("SELECT port FROM instances UNION SELECT rcon_port FROM instances WHERE rcon_port IS NOT NULL")
			.fetch_all(self.db.pool())
			.await?;
		Ok(rows.into_iter().filter_map(|port| u16::try_from(port).ok()).collect())
	}
}
