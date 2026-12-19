use obsidian_common::{CommonError, InstanceId, Result};

use crate::dump;
use crate::manager::DatabaseManager;
use crate::model::{DatabaseOverview, HostOption, InstanceDatabase, NewDatabase};
use crate::names;
use crate::server::Account;
use crate::store::{self, DatabaseRow, HostRow, timestamp};

impl DatabaseRow {
	fn account(&self) -> Account<'_> {
		Account { database: &self.name, username: &self.username, remote: &self.remote }
	}
}

impl DatabaseManager {
	pub async fn overview(&self, instance: InstanceId) -> Result<DatabaseOverview> {
		let hosts = store::hosts(self.pool()).await?;
		let databases = store::databases(self.pool(), instance)
			.await?
			.iter()
			.map(|row| self.view(row, host_of(&hosts, row.host_id)?))
			.collect::<Result<_>>()?;
		Ok(DatabaseOverview {
			databases,
			limit: self.limit(instance).await?,
			hosts: hosts
				.iter()
				.map(|host| HostOption {
					id: host.id,
					name: host.name.clone(),
					address: host.address().to_owned(),
					port: host.port(),
					available: !host.is_full(),
				})
				.collect(),
			dumps_available: dump::available(),
		})
	}

	pub async fn name_of(&self, instance: InstanceId, id: i64) -> Result<String> {
		Ok(store::database(self.pool(), instance, id).await?.name)
	}

	pub async fn create(&self, instance: InstanceId, request: NewDatabase) -> Result<InstanceDatabase> {
		let name = names::database_name(instance, &request.name)?;
		let remote = names::remote(request.remote.as_deref())?;
		let _changes = self.changes.lock().await;
		let host = store::host(self.pool(), request.host_id).await?;
		let existing = store::databases(self.pool(), instance).await?;
		let limit = self.limit(instance).await?.limit;
		if existing.len() >= limit as usize {
			return Err(CommonError::Conflict(format!("this server has reached its limit of {limit} database(s)")));
		}
		if host.is_full() {
			return Err(CommonError::Conflict(format!("{} has no room for more databases", host.name)));
		}
		if existing.iter().any(|row| row.host_id == host.id && row.name == name) {
			return Err(CommonError::Conflict(format!("{name} already exists")));
		}
		let password = names::password();
		let mut row = DatabaseRow {
			id: 0,
			instance_id: instance,
			host_id: host.id,
			name,
			username: names::username(instance),
			password: self.seal(&password)?,
			remote,
			created_at: 0,
		};
		let admin = self.unseal(&host.password)?;
		let target = Self::target(&host, &admin);
		target.create(&row.account(), &password).await?;
		row.id = match store::insert_database(self.pool(), &row).await {
			Ok(id) => id,
			Err(error) => {
				if let Err(cleanup) = target.drop(&row.account()).await {
					tracing::warn!(%cleanup, database = %row.name, "could not remove a database whose record failed to save");
				}
				return Err(error);
			}
		};
		self.save_now().await;
		let row = store::database(self.pool(), instance, row.id).await?;
		self.view(&row, &host)
	}

	pub async fn rotate(&self, instance: InstanceId, id: i64) -> Result<InstanceDatabase> {
		let _changes = self.changes.lock().await;
		let row = store::database(self.pool(), instance, id).await?;
		let host = store::host(self.pool(), row.host_id).await?;
		let password = names::password();
		let admin = self.unseal(&host.password)?;
		Self::target(&host, &admin).set_password(&row.account(), &password).await?;
		store::set_password(self.pool(), row.id, &self.seal(&password)?).await?;
		self.save_now().await;
		let row = store::database(self.pool(), instance, id).await?;
		self.view(&row, &host)
	}

	/// With `force`, the record goes even when the host can't be reached, which leaves the database behind on it.
	pub async fn remove(&self, instance: InstanceId, id: i64, force: bool) -> Result<()> {
		let _changes = self.changes.lock().await;
		let row = store::database(self.pool(), instance, id).await?;
		if let Err(error) = self.drop_on_host(&row).await {
			if !force {
				return Err(error);
			}
			tracing::warn!(%error, database = %row.name, "forgetting a database its host could not remove");
		}
		store::delete_database(self.pool(), row.id).await
	}

	/// Removes every database of a server from its host. Returns what could not be removed, one line each.
	pub async fn remove_all(&self, instance: InstanceId) -> Result<Vec<String>> {
		let _changes = self.changes.lock().await;
		let mut failures = Vec::new();
		for row in store::databases(self.pool(), instance).await? {
			match self.drop_on_host(&row).await {
				Ok(()) => store::delete_database(self.pool(), row.id).await?,
				Err(error) => failures.push(format!("{}: {error}", row.name)),
			}
		}
		Ok(failures)
	}

	async fn drop_on_host(&self, row: &DatabaseRow) -> Result<()> {
		let host = store::host(self.pool(), row.host_id).await?;
		let admin = self.unseal(&host.password)?;
		Self::target(&host, &admin).drop(&row.account()).await
	}

	pub(crate) fn view(&self, row: &DatabaseRow, host: &HostRow) -> Result<InstanceDatabase> {
		let address = host.address().to_owned();
		let port = host.port();
		let bracketed = if address.contains(':') { format!("[{address}]") } else { address.clone() };
		Ok(InstanceDatabase {
			id: row.id,
			instance_id: row.instance_id,
			host_id: host.id,
			host_name: host.name.clone(),
			jdbc_url: format!("jdbc:mysql://{bracketed}:{port}/{}", row.name),
			address,
			port,
			name: row.name.clone(),
			username: row.username.clone(),
			password: self.unseal(&row.password)?,
			remote: row.remote.clone(),
			dumped_at: dump::dumped_at(&dump::dump_dir(&self.instance_dir(row.instance_id)), &row.name),
			created_at: timestamp(row.created_at),
		})
	}
}

pub(crate) fn host_of(hosts: &[HostRow], id: i64) -> Result<&HostRow> {
	hosts.iter().find(|host| host.id == id).ok_or_else(|| CommonError::NotFound(format!("database host {id}")))
}
