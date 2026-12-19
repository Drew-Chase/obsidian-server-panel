//! The agent's own SQLite database: accounts, held names, published ports, route sets and panel tokens.

mod accounts;
mod allocate;
mod tokens;

use std::net::Ipv4Addr;
use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use obsidian_hosting_api::AccountSlug;
use serde::{Deserialize, Serialize};
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{FromRow, SqlitePool};
use utoipa::ToSchema;

pub use self::accounts::NewAccount;
pub use self::allocate::PortLease;
pub use self::tokens::token_hash;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// How long a name stays blocked after a rename or a deletion.
pub const HOLD: Duration = Duration::from_secs(7 * 24 * 60 * 60);

#[derive(Debug, thiserror::Error)]
pub enum RegistryError {
	#[error(transparent)]
	Sqlx(#[from] sqlx::Error),
	#[error(transparent)]
	Migrate(#[from] sqlx::migrate::MigrateError),
	#[error("the account name \"{0}\" is taken")]
	SlugTaken(String),
	#[error("the account name \"{0}\" was used recently and is held until {1}")]
	SlugHeld(String, i64),
	#[error("no account is named \"{0}\"")]
	NotFound(String),
	#[error("the port pool has {free} free ports, {wanted} are needed")]
	PortsExhausted { free: usize, wanted: usize },
	#[error("the hosting network has no free address left")]
	SubnetExhausted,
	#[error("the registry holds a value it cannot read: {0}")]
	Corrupt(String),
}

pub type Result<T, E = RegistryError> = std::result::Result<T, E>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum AccountState {
	Active,
	Suspended,
}

impl AccountState {
	fn as_str(self) -> &'static str {
		match self {
			Self::Active => "active",
			Self::Suspended => "suspended",
		}
	}
}

impl FromStr for AccountState {
	type Err = RegistryError;

	fn from_str(value: &str) -> Result<Self> {
		match value {
			"active" => Ok(Self::Active),
			"suspended" => Ok(Self::Suspended),
			other => Err(RegistryError::Corrupt(format!("account state \"{other}\""))),
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
	pub id: i64,
	pub slug: AccountSlug,
	pub tier: String,
	pub state: AccountState,
	pub container_ip: Ipv4Addr,
	pub disk_used_bytes: Option<u64>,
	pub disk_checked_at: Option<i64>,
	pub created_at: i64,
	pub updated_at: i64,
}

#[derive(FromRow)]
struct AccountRow {
	id: i64,
	slug: String,
	tier: String,
	state: String,
	container_ip: String,
	disk_used_bytes: Option<i64>,
	disk_checked_at: Option<i64>,
	created_at: i64,
	updated_at: i64,
}

/// `SELECT` of every account column, followed by the rest of the statement.
macro_rules! select_accounts {
	($rest:literal) => {
		concat!("SELECT id, slug, tier, state, container_ip, disk_used_bytes, disk_checked_at, created_at, updated_at", $rest)
	};
}
pub(crate) use select_accounts;

impl TryFrom<AccountRow> for Account {
	type Error = RegistryError;

	fn try_from(row: AccountRow) -> Result<Self> {
		Ok(Self {
			id: row.id,
			slug: AccountSlug::parse(&row.slug).map_err(|error| RegistryError::Corrupt(format!("account name \"{}\": {error}", row.slug)))?,
			tier: row.tier,
			state: row.state.parse()?,
			container_ip: row.container_ip.parse().map_err(|_| RegistryError::Corrupt(format!("container address \"{}\"", row.container_ip)))?,
			disk_used_bytes: row.disk_used_bytes.and_then(|bytes| u64::try_from(bytes).ok()),
			disk_checked_at: row.disk_checked_at,
			created_at: row.created_at,
			updated_at: row.updated_at,
		})
	}
}

#[derive(Debug, Clone)]
pub struct Registry {
	pool: SqlitePool,
}

impl Registry {
	pub async fn open(path: &Path) -> Result<Self> {
		if let Some(parent) = path.parent() {
			std::fs::create_dir_all(parent).map_err(|error| RegistryError::Sqlx(sqlx::Error::Io(error)))?;
		}
		let options = SqliteConnectOptions::new()
			.filename(path)
			.create_if_missing(true)
			.journal_mode(SqliteJournalMode::Wal)
			.foreign_keys(true)
			.busy_timeout(Duration::from_secs(10));
		let pool = SqlitePoolOptions::new().max_connections(4).connect_with(options).await?;
		Self::migrated(pool).await
	}

	/// A private in-memory registry. One connection, because each in-memory connection is its own database.
	pub async fn in_memory() -> Result<Self> {
		let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
		let pool = SqlitePoolOptions::new().max_connections(1).idle_timeout(None).max_lifetime(None).connect_with(options).await?;
		Self::migrated(pool).await
	}

	async fn migrated(pool: SqlitePool) -> Result<Self> {
		MIGRATOR.run(&pool).await?;
		Ok(Self { pool })
	}

	pub async fn close(&self) {
		self.pool.close().await;
	}
}

pub fn now() -> i64 {
	chrono::Utc::now().timestamp()
}

fn hold_seconds() -> i64 {
	i64::try_from(HOLD.as_secs()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests;
