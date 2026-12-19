//! Server slugs: the label players type in `{slug}.{account}.{domain}` on a hosted panel. Every server has one, so a
//! self-hosted panel that moves to hosting keeps its addresses. A changed slug keeps working for 7 days as an alias.

use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_db::slugs::{free_slug, is_taken};
use obsidian_hosting_api::{MAX_ALIASES, ServerSlug};
use sqlx::SqliteConnection;

use crate::manager::InstanceManager;

pub const ALIAS_DAYS: i64 = 7;
const SECS_PER_DAY: i64 = 24 * 60 * 60;

/// A slug someone asked for: a valid DNS label, not reserved or abusive, and not used by another server.
pub(crate) async fn requested(conn: &mut SqliteConnection, value: &str, except: Option<InstanceId>) -> Result<ServerSlug> {
	let value = value.trim().to_ascii_lowercase();
	let slug = ServerSlug::parse_new(&value).map_err(|error| CommonError::Invalid(format!("the address \"{value}\" cannot be used: {error}")))?;
	if is_taken(conn, slug.as_str(), except).await? {
		return Err(CommonError::Conflict(format!("the address \"{slug}\" is already used by another server")));
	}
	Ok(slug)
}

/// The slug a new server gets: the one asked for, or one made from its name.
pub(crate) async fn for_new(conn: &mut SqliteConnection, requested_slug: Option<&str>, name: &str) -> Result<ServerSlug> {
	match requested_slug.map(str::trim).filter(|slug| !slug.is_empty()) {
		Some(slug) => requested(conn, slug, None).await,
		None => free_slug(conn, name, None).await,
	}
}

/// Moves `id` to `new`, keeping `old` as an alias for [`ALIAS_DAYS`] days. Going back to an alias reclaims it.
pub(crate) async fn rename(conn: &mut SqliteConnection, id: InstanceId, old: &str, new: &ServerSlug) -> Result<()> {
	sqlx::query("DELETE FROM instance_slug_aliases WHERE slug = ? AND instance_id = ?").bind(new.as_str()).bind(id).execute(&mut *conn).await?;
	sqlx::query(
		"INSERT INTO instance_slug_aliases (slug, instance_id, expires_at) VALUES (?, ?, unixepoch() + ?) \
		 ON CONFLICT (slug) DO UPDATE SET instance_id = excluded.instance_id, expires_at = excluded.expires_at",
	)
	.bind(old)
	.bind(id)
	.bind(ALIAS_DAYS * SECS_PER_DAY)
	.execute(&mut *conn)
	.await?;
	sqlx::query(
		"DELETE FROM instance_slug_aliases WHERE instance_id = ?1 AND slug NOT IN \
		 (SELECT slug FROM instance_slug_aliases WHERE instance_id = ?1 ORDER BY expires_at DESC LIMIT ?2)",
	)
	.bind(id)
	.bind(MAX_ALIASES as i64)
	.execute(&mut *conn)
	.await?;
	sqlx::query("UPDATE instances SET slug = ?, updated_at = unixepoch() WHERE id = ?").bind(new.as_str()).bind(id).execute(&mut *conn).await?;
	Ok(())
}

impl InstanceManager {
	/// Checks a slug without taking it, for forms that show whether an address is free.
	pub async fn check_slug(&self, value: &str, except: Option<InstanceId>) -> Result<ServerSlug> {
		requested(&mut *self.db.pool().acquire().await?, value, except).await
	}

	/// A free slug made from `name`, as a new server would get it.
	pub async fn suggest_slug(&self, name: &str) -> Result<ServerSlug> {
		free_slug(&mut *self.db.pool().acquire().await?, name, None).await
	}

	/// The old slugs `id` still answers at, newest first.
	pub async fn slug_aliases(&self, id: InstanceId) -> Result<Vec<String>> {
		Ok(sqlx::query_scalar(
			"SELECT slug FROM instance_slug_aliases WHERE instance_id = ? AND expires_at > unixepoch() ORDER BY expires_at DESC",
		)
		.bind(id)
		.fetch_all(self.db.pool())
		.await?)
	}
}
