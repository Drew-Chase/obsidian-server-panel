use std::net::Ipv4Addr;

use ipnet::Ipv4Net;
use obsidian_hosting_api::AccountSlug;
use sqlx::SqliteConnection;

use super::allocate::{allocate_ports, free_ip, resize_extras};
use super::{Account, AccountRow, AccountState, Registry, RegistryError, Result, hold_seconds, select_accounts};
use crate::ports::PortPool;

#[derive(Debug, Clone)]
pub struct NewAccount<'a> {
	pub slug: &'a AccountSlug,
	pub tier: &'a str,
	pub extra_ports: u16,
	pub pool: PortPool,
	pub subnet: Ipv4Net,
	pub gateway: Ipv4Addr,
}

impl Registry {
	/// Adds the account with an address on the hosting network, its published ports and its SFTP port.
	pub async fn create_account(&self, new: &NewAccount<'_>, now: i64) -> Result<Account> {
		let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
		ensure_available(&mut tx, new.slug, None, now).await?;
		let ip = free_ip(&mut tx, new.subnet, new.gateway).await?;
		let id = sqlx::query_scalar::<_, i64>(
			"INSERT INTO accounts (slug, tier, state, container_ip, created_at, updated_at) VALUES (?, ?, 'active', ?, ?, ?) RETURNING id",
		)
		.bind(new.slug.as_str())
		.bind(new.tier)
		.bind(ip.to_string())
		.bind(now)
		.bind(now)
		.fetch_one(&mut *tx)
		.await?;
		allocate_ports(&mut tx, id, "sftp", 1, new.pool).await?;
		allocate_ports(&mut tx, id, "extra", usize::from(new.extra_ports), new.pool).await?;
		let account = fetch_by_id(&mut tx, id).await?;
		tx.commit().await?;
		Ok(account)
	}

	pub async fn account(&self, slug: &str) -> Result<Account> {
		let row = sqlx::query_as::<_, AccountRow>(select_accounts!(" FROM accounts WHERE slug = ?"))
			.bind(slug)
			.fetch_optional(&self.pool)
			.await?
			.ok_or_else(|| RegistryError::NotFound(slug.to_owned()))?;
		row.try_into()
	}

	pub async fn account_by_id(&self, id: i64) -> Result<Account> {
		let mut conn = self.pool.acquire().await?;
		fetch_by_id(&mut conn, id).await
	}

	pub async fn accounts(&self) -> Result<Vec<Account>> {
		let rows = sqlx::query_as::<_, AccountRow>(select_accounts!(" FROM accounts ORDER BY slug")).fetch_all(&self.pool).await?;
		rows.into_iter().map(Account::try_from).collect()
	}

	/// Changes the tier and grows or shrinks the account's published ports to `extra_ports`.
	/// Shrinking gives back the highest ports first.
	pub async fn set_tier(&self, id: i64, tier: &str, extra_ports: u16, pool: PortPool, now: i64) -> Result<Account> {
		let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
		sqlx::query("UPDATE accounts SET tier = ?, updated_at = ? WHERE id = ?").bind(tier).bind(now).bind(id).execute(&mut *tx).await?;
		resize_extras(&mut tx, id, usize::from(extra_ports), pool).await?;
		let account = fetch_by_id(&mut tx, id).await?;
		tx.commit().await?;
		Ok(account)
	}

	pub async fn set_state(&self, id: i64, state: AccountState, now: i64) -> Result<Account> {
		sqlx::query("UPDATE accounts SET state = ?, updated_at = ? WHERE id = ?").bind(state.as_str()).bind(now).bind(id).execute(&self.pool).await?;
		self.account_by_id(id).await
	}

	/// Moves the account to `to` and holds its old name for [`super::HOLD`]. Only this account may
	/// take the old name back while it is held.
	pub async fn rename(&self, id: i64, to: &AccountSlug, now: i64) -> Result<Account> {
		let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
		let old = fetch_by_id(&mut tx, id).await?;
		if old.slug == *to {
			return Ok(old);
		}
		ensure_available(&mut tx, to, Some(id), now).await?;
		sqlx::query("DELETE FROM slug_holds WHERE slug = ?").bind(to.as_str()).execute(&mut *tx).await?;
		sqlx::query("UPDATE accounts SET slug = ?, updated_at = ? WHERE id = ?").bind(to.as_str()).bind(now).bind(id).execute(&mut *tx).await?;
		hold(&mut tx, &old.slug, Some(id), None, now).await?;
		let account = fetch_by_id(&mut tx, id).await?;
		tx.commit().await?;
		Ok(account)
	}

	/// Removes the account with its ports, routes and tokens, and holds its name for [`super::HOLD`].
	/// A volume left on the host is noted on the hold, so a later delete can still remove it.
	pub async fn delete_account(&self, id: i64, kept_volume: Option<&str>, now: i64) -> Result<()> {
		let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
		let account = fetch_by_id(&mut tx, id).await?;
		hold(&mut tx, &account.slug, None, kept_volume, now).await?;
		sqlx::query("DELETE FROM accounts WHERE id = ?").bind(id).execute(&mut *tx).await?;
		tx.commit().await?;
		Ok(())
	}

	/// The live hold on `slug`: the account that may take it back, if any, and when it expires.
	pub async fn hold(&self, slug: &str, now: i64) -> Result<Option<(Option<i64>, i64)>> {
		Ok(sqlx::query_as::<_, (Option<i64>, i64)>("SELECT account_id, expires_at FROM slug_holds WHERE slug = ? AND expires_at > ?")
			.bind(slug)
			.bind(now)
			.fetch_optional(&self.pool)
			.await?)
	}

	/// The volume a deleted account left behind, while its name is held.
	pub async fn held_volume(&self, slug: &str, now: i64) -> Result<Option<String>> {
		Ok(sqlx::query_scalar::<_, Option<String>>("SELECT volume FROM slug_holds WHERE slug = ? AND expires_at > ?")
			.bind(slug)
			.bind(now)
			.fetch_optional(&self.pool)
			.await?
			.flatten())
	}

	pub async fn forget_held_volume(&self, slug: &str) -> Result<()> {
		sqlx::query("UPDATE slug_holds SET volume = NULL WHERE slug = ?").bind(slug).execute(&self.pool).await?;
		Ok(())
	}

	/// Fails when `slug` belongs to an account or is held for anyone but `claimant`.
	pub async fn check_available(&self, slug: &AccountSlug, claimant: Option<i64>, now: i64) -> Result<()> {
		let mut conn = self.pool.acquire().await?;
		ensure_available(&mut conn, slug, claimant, now).await
	}

	pub async fn prune_holds(&self, now: i64) -> Result<u64> {
		Ok(sqlx::query("DELETE FROM slug_holds WHERE expires_at <= ?").bind(now).execute(&self.pool).await?.rows_affected())
	}

	pub async fn set_disk_usage(&self, id: i64, bytes: u64, now: i64) -> Result<()> {
		let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
		sqlx::query("UPDATE accounts SET disk_used_bytes = ?, disk_checked_at = ? WHERE id = ?").bind(bytes).bind(now).bind(id).execute(&self.pool).await?;
		Ok(())
	}
}

async fn fetch_by_id(conn: &mut SqliteConnection, id: i64) -> Result<Account> {
	let row = sqlx::query_as::<_, AccountRow>(select_accounts!(" FROM accounts WHERE id = ?"))
		.bind(id)
		.fetch_optional(&mut *conn)
		.await?
		.ok_or_else(|| RegistryError::NotFound(format!("#{id}")))?;
	row.try_into()
}

async fn ensure_available(conn: &mut SqliteConnection, slug: &AccountSlug, claimant: Option<i64>, now: i64) -> Result<()> {
	let taken = sqlx::query_scalar::<_, i64>("SELECT id FROM accounts WHERE slug = ?").bind(slug.as_str()).fetch_optional(&mut *conn).await?;
	if taken.is_some() {
		return Err(RegistryError::SlugTaken(slug.to_string()));
	}
	let held = sqlx::query_as::<_, (Option<i64>, i64)>("SELECT account_id, expires_at FROM slug_holds WHERE slug = ? AND expires_at > ?")
		.bind(slug.as_str())
		.bind(now)
		.fetch_optional(&mut *conn)
		.await?;
	match held {
		Some((owner, expires_at)) if owner.is_none() || owner != claimant => Err(RegistryError::SlugHeld(slug.to_string(), expires_at)),
		_ => Ok(()),
	}
}

async fn hold(conn: &mut SqliteConnection, slug: &AccountSlug, owner: Option<i64>, volume: Option<&str>, now: i64) -> Result<()> {
	sqlx::query(
		"INSERT INTO slug_holds (slug, account_id, volume, expires_at) VALUES (?, ?, ?, ?) \
		 ON CONFLICT (slug) DO UPDATE SET account_id = excluded.account_id, volume = excluded.volume, expires_at = excluded.expires_at",
	)
	.bind(slug.as_str())
	.bind(owner)
	.bind(volume)
	.bind(now.saturating_add(hold_seconds()))
	.execute(&mut *conn)
	.await?;
	Ok(())
}
