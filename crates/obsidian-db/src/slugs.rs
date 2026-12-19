//! Server slugs, unique across the panel's servers and the old slugs they still answer at.

use obsidian_common::{CommonError, Result};
use obsidian_hosting_api::ServerSlug;
use sqlx::{SqliteConnection, SqlitePool};

const FALLBACK: &str = "server";
const MAX_SUFFIX: u32 = 100_000;

/// Whether `slug` belongs to a server other than `except`, as its slug or as an alias that has not expired.
pub async fn is_taken(conn: &mut SqliteConnection, slug: &str, except: Option<i64>) -> Result<bool> {
	Ok(sqlx::query_scalar(
		"SELECT EXISTS (SELECT 1 FROM instances WHERE slug = ?1 AND id IS NOT ?2) \
		 OR EXISTS (SELECT 1 FROM instance_slug_aliases WHERE slug = ?1 AND instance_id IS NOT ?2 AND expires_at > unixepoch())",
	)
	.bind(slug)
	.bind(except)
	.fetch_one(conn)
	.await?)
}

/// A slug made from `name` that no other server uses. A name that yields no usable slug becomes `server`, and a
/// taken one gets a number: `survival-2`.
pub async fn free_slug(conn: &mut SqliteConnection, name: &str, except: Option<i64>) -> Result<ServerSlug> {
	let base = ServerSlug::suggest(name)
		.filter(|slug| ServerSlug::parse_new(slug.as_str()).is_ok())
		.unwrap_or_else(|| ServerSlug::parse(FALLBACK).expect("the fallback slug is valid"));
	if !is_taken(conn, base.as_str(), except).await? {
		return Ok(base);
	}
	for n in 2..MAX_SUFFIX {
		let candidate = base.with_suffix(n);
		if !is_taken(conn, candidate.as_str(), except).await? {
			return Ok(candidate);
		}
	}
	Err(CommonError::Conflict(format!("no free address is left for {name}")))
}

/// Gives every server without a slug one made from its name, oldest first, so the older of two servers with the
/// same name keeps the plain slug.
pub(crate) async fn backfill(pool: &SqlitePool) -> Result<()> {
	let mut tx = pool.begin().await?;
	sqlx::query("DELETE FROM instance_slug_aliases WHERE expires_at <= unixepoch()").execute(&mut *tx).await?;
	let missing: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM instances WHERE slug IS NULL ORDER BY id").fetch_all(&mut *tx).await?;
	if missing.is_empty() {
		return Ok(());
	}
	for (id, name) in missing {
		let slug = free_slug(&mut tx, &name, Some(id)).await?;
		sqlx::query("UPDATE instances SET slug = ? WHERE id = ?").bind(slug.as_str()).bind(id).execute(&mut *tx).await?;
	}
	tx.commit().await?;
	Ok(())
}
