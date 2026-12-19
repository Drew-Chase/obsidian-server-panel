use obsidian_auth::SecretBox;
use std::path::PathBuf;

use obsidian_common::{CommonError, InstanceId, Paths, Result};
use obsidian_db::Db;
use sqlx::SqlitePool;
use tokio::sync::Mutex;

use crate::managed::ManagedHost;
use crate::model::{DEFAULT_PORT, DatabaseHost, DatabaseLimit, DefaultLimit, HostCheck, HostInput};
use crate::names;
use crate::server::Target;
use crate::store::{self, HostRow, NewHostRow};

const DEFAULT_LIMIT_KEY: &str = "database_default_limit";
/// Databases a server may have unless an administrator changes it.
pub const DEFAULT_LIMIT: u32 = 2;
const MANAGED_HOST_NAME: &str = "Default";

pub struct DatabaseManager {
	db: Db,
	secrets: SecretBox,
	paths: Paths,
	env_limit: Option<u32>,
	/// Serialises changes, so two requests can't both take the last free database slot.
	pub(crate) changes: Mutex<()>,
}

impl DatabaseManager {
	pub fn new(db: Db, secrets: SecretBox, paths: Paths, env_limit: Option<u32>) -> Self {
		Self { db, secrets, paths, env_limit, changes: Mutex::new(()) }
	}

	pub(crate) fn instance_dir(&self, instance: InstanceId) -> PathBuf {
		self.paths.instance_dir(instance)
	}

	pub(crate) fn pool(&self) -> &SqlitePool {
		self.db.pool()
	}

	/// Writes the panel database to disk at once, because a password the host already uses must not be lost to a crash
	/// before the next periodic save.
	pub(crate) async fn save_now(&self) {
		if let Err(error) = self.db.flush().await {
			tracing::warn!(%error, "could not save new database credentials to disk");
		}
	}

	pub(crate) fn seal(&self, secret: &str) -> Result<String> {
		self.secrets.seal(secret.as_bytes())
	}

	pub(crate) fn unseal(&self, sealed: &str) -> Result<String> {
		String::from_utf8(self.secrets.open(sealed)?).map_err(|_| CommonError::Other("corrupt secret".into()))
	}

	pub(crate) fn target<'a>(host: &'a HostRow, password: &'a str) -> Target<'a> {
		Target { name: &host.name, host: &host.host, port: host.port(), username: &host.username, password }
	}

	pub async fn hosts(&self) -> Result<Vec<DatabaseHost>> {
		Ok(store::hosts(self.pool()).await?.iter().map(HostRow::view).collect())
	}

	/// Saves a host after checking that the panel can sign in to it.
	pub async fn add_host(&self, input: HostInput) -> Result<DatabaseHost> {
		let password = input
			.password
			.clone()
			.filter(|password| !password.is_empty())
			.ok_or_else(|| CommonError::Invalid("enter the password of the host's admin account".into()))?;
		let fields = Fields::parse(&input)?;
		fields.check(&password).await?;
		let sealed = self.seal(&password)?;
		let _changes = self.changes.lock().await;
		let id = store::insert_host(self.pool(), &fields.row(&sealed, false)).await?;
		Ok(store::host(self.pool(), id).await?.view())
	}

	pub async fn update_host(&self, id: i64, input: HostInput) -> Result<DatabaseHost> {
		let current = store::host(self.pool(), id).await?;
		ensure_editable(&current)?;
		let fields = Fields::parse(&input)?;
		let (password, sealed) = match input.password.filter(|password| !password.is_empty()) {
			Some(password) => {
				let sealed = self.seal(&password)?;
				(password, sealed)
			}
			None => (self.unseal(&current.password)?, current.password.clone()),
		};
		fields.check(&password).await?;
		let _changes = self.changes.lock().await;
		store::update_host(self.pool(), id, &fields.row(&sealed, false)).await?;
		Ok(store::host(self.pool(), id).await?.view())
	}

	pub async fn remove_host(&self, id: i64) -> Result<()> {
		let _changes = self.changes.lock().await;
		let host = store::host(self.pool(), id).await?;
		ensure_editable(&host)?;
		if host.databases > 0 {
			return Err(CommonError::Conflict(format!(
				"{} still holds {} database(s); delete them first",
				host.name, host.databases
			)));
		}
		store::delete_host(self.pool(), id).await
	}

	pub async fn check_host(&self, id: i64) -> Result<HostCheck> {
		let host = store::host(self.pool(), id).await?;
		let password = self.unseal(&host.password)?;
		Ok(HostCheck { version: Self::target(&host, &password).version().await? })
	}

	/// Keeps the host from `OBSIDIAN_DATABASE_HOST` in step with the environment. Without the variable, a host it
	/// added before becomes an ordinary, editable one.
	pub async fn sync_managed_host(&self, url: Option<&str>) -> Result<()> {
		let _changes = self.changes.lock().await;
		let Some(url) = url.map(str::trim).filter(|url| !url.is_empty()) else {
			return store::release_managed(self.pool()).await;
		};
		let managed = ManagedHost::parse(url)?;
		let current = match store::managed_host(self.pool()).await? {
			Some(row) => Some(row),
			None => store::hosts(self.pool()).await?.into_iter().find(|row| row.name == managed.name(MANAGED_HOST_NAME)),
		};
		let sealed = self.seal(&managed.password)?;
		let row = NewHostRow {
			name: managed.name(MANAGED_HOST_NAME),
			host: &managed.host,
			port: managed.port,
			username: &managed.username,
			password: &sealed,
			public_host: managed.public_host.as_deref(),
			max_databases: managed.max_databases,
			managed: true,
		};
		match current {
			Some(current) => store::update_host(self.pool(), current.id, &row).await,
			None => store::insert_host(self.pool(), &row).await.map(drop),
		}
	}

	pub async fn default_limit(&self) -> Result<DefaultLimit> {
		if let Some(limit) = self.env_limit {
			return Ok(DefaultLimit { limit, source: Some("env".into()) });
		}
		let stored = store::setting(self.pool(), DEFAULT_LIMIT_KEY).await?.and_then(|value| value.trim().parse().ok());
		Ok(DefaultLimit { limit: stored.unwrap_or(DEFAULT_LIMIT), source: stored.map(|_| "panel".into()) })
	}

	pub async fn set_default_limit(&self, limit: u32) -> Result<DefaultLimit> {
		if self.env_limit.is_some() {
			return Err(CommonError::Conflict("OBSIDIAN_DATABASE_LIMIT sets the default limit".into()));
		}
		store::set_setting(self.pool(), DEFAULT_LIMIT_KEY, &limit.to_string()).await?;
		self.default_limit().await
	}

	pub async fn limit(&self, instance: InstanceId) -> Result<DatabaseLimit> {
		Ok(match store::limit(self.pool(), instance).await? {
			Some(limit) => DatabaseLimit { limit, custom: true },
			None => DatabaseLimit { limit: self.default_limit().await?.limit, custom: false },
		})
	}

	/// `None` returns the server to the panel default.
	pub async fn set_limit(&self, instance: InstanceId, limit: Option<u32>) -> Result<DatabaseLimit> {
		store::set_limit(self.pool(), instance, limit).await?;
		self.limit(instance).await
	}
}

fn ensure_editable(host: &HostRow) -> Result<()> {
	if host.managed {
		return Err(CommonError::Conflict(format!("{} comes from OBSIDIAN_DATABASE_HOST and is read-only", host.name)));
	}
	Ok(())
}

struct Fields {
	name: String,
	host: String,
	port: u16,
	username: String,
	public_host: Option<String>,
	max_databases: Option<u32>,
}

impl Fields {
	fn parse(input: &HostInput) -> Result<Self> {
		let username = input.username.trim();
		if username.is_empty() {
			return Err(CommonError::Invalid("enter the username of the host's admin account".into()));
		}
		let public_host = match input.public_host.as_deref().map(str::trim) {
			None | Some("") => None,
			Some(public) => Some(names::address(public, "public address")?),
		};
		Ok(Self {
			name: names::host_name(&input.name)?,
			host: names::address(&input.host, "host address")?,
			port: input.port.filter(|port| *port > 0).unwrap_or(DEFAULT_PORT),
			username: username.to_owned(),
			public_host,
			max_databases: input.max_databases,
		})
	}

	async fn check(&self, password: &str) -> Result<()> {
		let target = Target { name: &self.name, host: &self.host, port: self.port, username: &self.username, password };
		target.version().await.map(drop)
	}

	fn row<'a>(&'a self, sealed: &'a str, managed: bool) -> NewHostRow<'a> {
		NewHostRow {
			name: &self.name,
			host: &self.host,
			port: self.port,
			username: &self.username,
			password: sealed,
			public_host: self.public_host.as_deref(),
			max_databases: self.max_databases,
			managed,
		}
	}
}
