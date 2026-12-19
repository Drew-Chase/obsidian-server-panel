//! Suspended servers keep their files, backups and settings but cannot run. A server is suspended on its own or
//! through its owner's account.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result, UserId};
use serde::Serialize;
use sqlx::FromRow;
use utoipa::ToSchema;

use crate::manager::InstanceManager;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SuspensionScope {
	Server,
	Account,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct Suspension {
	/// `account` when the owner's whole account is suspended.
	pub scope: SuspensionScope,
	pub reason: Option<String>,
	pub since: DateTime<Utc>,
}

#[derive(FromRow)]
struct SuspensionRow {
	id: InstanceId,
	server_at: Option<i64>,
	server_reason: Option<String>,
	account_at: Option<i64>,
	account_reason: Option<String>,
}

impl SuspensionRow {
	fn suspension(self) -> Option<Suspension> {
		let (scope, at, reason) = match (self.server_at, self.account_at) {
			(Some(at), _) => (SuspensionScope::Server, at, self.server_reason),
			(None, Some(at)) => (SuspensionScope::Account, at, self.account_reason),
			(None, None) => return None,
		};
		Some(Suspension { scope, reason, since: DateTime::from_timestamp(at, 0).unwrap_or_default() })
	}
}

macro_rules! suspension_select {
	($tail:literal) => {
		concat!(
			"SELECT i.id, i.suspended_at AS server_at, i.suspension_reason AS server_reason, ",
			"o.suspended_at AS account_at, o.suspension_reason AS account_reason ",
			"FROM instances i JOIN users o ON o.id = i.owner_id ",
			$tail
		)
	};
}

impl InstanceManager {
	pub async fn suspension(&self, id: InstanceId) -> Result<Option<Suspension>> {
		let row: Option<SuspensionRow> = sqlx::query_as(suspension_select!("WHERE i.id = ?"))
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?;
		match row {
			Some(row) => Ok(row.suspension()),
			None => Err(CommonError::NotFound(format!("instance {id}"))),
		}
	}

	/// Every suspended server, for lists.
	pub async fn suspensions(&self) -> Result<HashMap<InstanceId, Suspension>> {
		let rows: Vec<SuspensionRow> =
			sqlx::query_as(suspension_select!("WHERE i.suspended_at IS NOT NULL OR o.suspended_at IS NOT NULL"))
				.fetch_all(self.db.pool())
				.await?;
		Ok(rows.into_iter().filter_map(|row| Some((row.id, row.suspension()?))).collect())
	}

	pub(crate) async fn ensure_not_suspended(&self, id: InstanceId) -> Result<()> {
		match self.suspension(id).await? {
			Some(Suspension { scope: SuspensionScope::Account, .. }) => {
				Err(CommonError::Forbidden("the owner's account is suspended, so this server can't start".into()))
			}
			Some(_) => Err(CommonError::Forbidden("this server is suspended, so it can't start".into())),
			None => Ok(()),
		}
	}

	/// Suspends a server, or updates the reason of a suspended one, and stops it in the background. Returns true when
	/// it was not suspended before.
	pub async fn suspend(&self, id: InstanceId, reason: Option<&str>) -> Result<bool> {
		let reason = obsidian_auth::suspension_reason(reason)?;
		let before: Option<Option<i64>> = sqlx::query_scalar("SELECT suspended_at FROM instances WHERE id = ?")
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?;
		let Some(before) = before else {
			return Err(CommonError::NotFound(format!("instance {id}")));
		};
		sqlx::query(
			"UPDATE instances SET suspended_at = coalesce(suspended_at, unixepoch()), suspension_reason = ? WHERE id = ?",
		)
		.bind(reason)
		.bind(id)
		.execute(self.db.pool())
		.await?;
		self.halt_in_background(vec![id]);
		Ok(before.is_none())
	}

	/// Lifts a server's own suspension. It stays unable to start while its owner's account is suspended. Returns false
	/// when the server was not suspended on its own.
	pub async fn unsuspend(&self, id: InstanceId) -> Result<bool> {
		let before: Option<Option<i64>> = sqlx::query_scalar("SELECT suspended_at FROM instances WHERE id = ?")
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?;
		match before {
			None => Err(CommonError::NotFound(format!("instance {id}"))),
			Some(None) => Ok(false),
			Some(Some(_)) => {
				sqlx::query("UPDATE instances SET suspended_at = NULL, suspension_reason = NULL WHERE id = ?")
					.bind(id)
					.execute(self.db.pool())
					.await?;
				self.rest(id).await;
				Ok(true)
			}
		}
	}

	pub async fn owned_by(&self, owner: UserId) -> Result<Vec<InstanceId>> {
		Ok(sqlx::query_scalar("SELECT id FROM instances WHERE owner_id = ? ORDER BY id")
			.bind(owner)
			.fetch_all(self.db.pool())
			.await?)
	}

	/// Stops the given servers without making the caller wait for them.
	pub fn halt_in_background(&self, ids: Vec<InstanceId>) {
		for id in ids {
			let manager = self.clone();
			tokio::spawn(async move {
				if let Err(error) = manager.halt(id).await {
					tracing::warn!(%error, instance = id, "could not stop a suspended server");
				}
			});
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn row(server_at: Option<i64>, account_at: Option<i64>) -> SuspensionRow {
		SuspensionRow {
			id: 1,
			server_at,
			server_reason: Some("server".into()),
			account_at,
			account_reason: Some("account".into()),
		}
	}

	#[test]
	fn the_server_suspension_wins_over_the_account() {
		let both = row(Some(10), Some(20)).suspension().expect("suspended");
		assert_eq!(both.scope, SuspensionScope::Server);
		assert_eq!(both.reason.as_deref(), Some("server"));
		let account = row(None, Some(20)).suspension().expect("suspended");
		assert_eq!(account.scope, SuspensionScope::Account);
		assert_eq!(account.since.timestamp(), 20);
		assert!(row(None, None).suspension().is_none());
	}
}
