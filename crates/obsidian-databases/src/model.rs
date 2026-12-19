use chrono::{DateTime, Utc};
use obsidian_common::InstanceId;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const DEFAULT_PORT: u16 = 3306;

/// A MySQL or MariaDB server the panel creates databases on. The admin password never leaves the panel.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DatabaseHost {
	pub id: i64,
	pub name: String,
	/// Address the panel connects to.
	pub host: String,
	pub port: u16,
	pub username: String,
	/// Address shown to users and their servers. `None` means `host`.
	pub public_host: Option<String>,
	/// Most databases the host takes across all servers. `None` is unlimited.
	pub max_databases: Option<u32>,
	/// True while `OBSIDIAN_DATABASE_HOST` provides the host, which makes it read-only here.
	pub managed: bool,
	pub databases: u32,
	pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct HostInput {
	pub name: String,
	pub host: String,
	/// Defaults to 3306.
	pub port: Option<u16>,
	pub username: String,
	/// Required for a new host. Omit it on an update to keep the stored one.
	pub password: Option<String>,
	pub public_host: Option<String>,
	pub max_databases: Option<u32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HostCheck {
	/// Server version the host reported.
	pub version: String,
}

/// What a server member sees of a host when picking one.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HostOption {
	pub id: i64,
	pub name: String,
	pub address: String,
	pub port: u16,
	/// False when the host has reached its own database limit.
	pub available: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct InstanceDatabase {
	pub id: i64,
	pub instance_id: InstanceId,
	pub host_id: i64,
	pub host_name: String,
	/// Address to connect to: the host's public address when it has one.
	pub address: String,
	pub port: u16,
	pub name: String,
	pub username: String,
	pub password: String,
	/// Where the account may connect from, `%` for anywhere.
	pub remote: String,
	pub jdbc_url: String,
	/// When the dump in the server folder was written, if there is one. Backups carry it, and an import loads it.
	pub dumped_at: Option<DateTime<Utc>>,
	pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewDatabase {
	pub host_id: i64,
	/// Letters, digits and underscores. The database is named `s{server id}_{name}`.
	pub name: String,
	/// `%` (the default), an address, a hostname or `address/netmask`.
	pub remote: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DatabaseLimit {
	/// Databases this server may have.
	pub limit: u32,
	/// True when an administrator set a limit for this server instead of the panel default.
	pub custom: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DatabaseOverview {
	pub databases: Vec<InstanceDatabase>,
	pub limit: DatabaseLimit,
	pub hosts: Vec<HostOption>,
	/// True when `mariadb-dump` or `mysqldump` is installed, so backups include the databases.
	pub dumps_available: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DefaultLimit {
	pub limit: u32,
	/// `env` when `OBSIDIAN_DATABASE_LIMIT` pins it read-only, `panel` when stored in the panel.
	pub source: Option<String>,
}
