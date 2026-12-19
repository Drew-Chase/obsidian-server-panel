use std::time::Duration;

use obsidian_common::{CommonError, Result};
use sqlx::mysql::{MySqlConnectOptions, MySqlConnection, MySqlDatabaseError, MySqlSslMode};
use sqlx::{AssertSqlSafe, Connection};

use crate::names::{account, ident, literal};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);
const ER_DB_CREATE_EXISTS: u16 = 1007;
const ER_CANNOT_USER: u16 = 1396;

/// Admin credentials for one MySQL or MariaDB server.
pub struct Target<'a> {
	pub name: &'a str,
	pub host: &'a str,
	pub port: u16,
	pub username: &'a str,
	pub password: &'a str,
}

pub struct Account<'a> {
	pub database: &'a str,
	pub username: &'a str,
	pub remote: &'a str,
}

struct Session<'a> {
	name: &'a str,
	conn: MySqlConnection,
}

impl Target<'_> {
	async fn open(&self) -> Result<Session<'_>> {
		let options = MySqlConnectOptions::new()
			.host(self.host)
			.port(self.port)
			.username(self.username)
			.password(self.password)
			.ssl_mode(MySqlSslMode::Preferred);
		let conn = tokio::time::timeout(CONNECT_TIMEOUT, MySqlConnection::connect_with(&options))
			.await
			.map_err(|_| unavailable(self.name, "timed out connecting"))?
			.map_err(|error| unavailable(self.name, &error.to_string()))?;
		Ok(Session { name: self.name, conn })
	}

	pub async fn version(&self) -> Result<String> {
		let mut session = self.open().await?;
		let version = sqlx::query_scalar::<_, String>("SELECT VERSION()")
			.fetch_one(&mut session.conn)
			.await
			.map_err(|error| unavailable(self.name, &error.to_string()))?;
		session.close().await;
		Ok(version)
	}

	/// Creates the database and its account. Anything it made is removed again if a later step fails.
	pub async fn create(&self, target: &Account<'_>, password: &str) -> Result<()> {
		let mut session = self.open().await?;
		session
			.run(format!("CREATE DATABASE {} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci", ident(target.database)))
			.await?;
		let user = account(target.username, target.remote);
		let mut created_user = false;
		let granted = async {
			session.run(format!("CREATE USER {user} IDENTIFIED BY {}", literal(password))).await?;
			created_user = true;
			session.run(format!("GRANT ALL PRIVILEGES ON {}.* TO {user}", ident(target.database))).await
		}
		.await;
		if let Err(error) = granted {
			if created_user {
				let _ = session.run(format!("DROP USER IF EXISTS {user}")).await;
			}
			let _ = session.run(format!("DROP DATABASE IF EXISTS {}", ident(target.database))).await;
			session.close().await;
			return Err(error);
		}
		session.close().await;
		Ok(())
	}

	pub async fn set_password(&self, target: &Account<'_>, password: &str) -> Result<()> {
		let mut session = self.open().await?;
		let outcome = session
			.run(format!("ALTER USER {} IDENTIFIED BY {}", account(target.username, target.remote), literal(password)))
			.await;
		session.close().await;
		outcome
	}

	pub async fn drop(&self, target: &Account<'_>) -> Result<()> {
		let mut session = self.open().await?;
		let outcome = async {
			session.run(format!("DROP USER IF EXISTS {}", account(target.username, target.remote))).await?;
			session.run(format!("DROP DATABASE IF EXISTS {}", ident(target.database))).await
		}
		.await;
		session.close().await;
		outcome
	}
}

impl Session<'_> {
	async fn run(&mut self, sql: String) -> Result<()> {
		let statement = sqlx::raw_sql(AssertSqlSafe(sql)).execute(&mut self.conn);
		match tokio::time::timeout(STATEMENT_TIMEOUT, statement).await {
			Err(_) => Err(unavailable(self.name, "timed out")),
			Ok(Ok(_)) => Ok(()),
			Ok(Err(sqlx::Error::Database(error))) => Err(match error.try_downcast_ref::<MySqlDatabaseError>().map(MySqlDatabaseError::number) {
				Some(ER_DB_CREATE_EXISTS) => CommonError::Conflict("a database with this name already exists on the host".into()),
				Some(ER_CANNOT_USER) => CommonError::Conflict("the host rejected the database account, which already exists or is missing there".into()),
				_ => unavailable(self.name, error.message()),
			}),
			Ok(Err(error)) => Err(unavailable(self.name, &error.to_string())),
		}
	}

	async fn close(self) {
		let _ = self.conn.close().await;
	}
}

fn unavailable(host: &str, message: &str) -> CommonError {
	CommonError::Unavailable(format!("database host {host}: {message}"))
}
