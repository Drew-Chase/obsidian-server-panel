use obsidian_hosting_api::RouteSet;
use sha2::{Digest, Sha256};

use super::{Account, AccountRow, Registry, RegistryError, Result, select_accounts};

const TOKEN_BYTES: usize = 32;

pub fn token_hash(token: &str) -> String {
	hex::encode(Sha256::digest(token.as_bytes()))
}

impl Registry {
	/// Replaces the account's panel token with a new one and returns it. Only its hash is stored.
	pub async fn issue_token(&self, account_id: i64, now: i64) -> Result<String> {
		let token = hex::encode(rand::random::<[u8; TOKEN_BYTES]>());
		let mut tx = self.pool.begin().await?;
		sqlx::query("DELETE FROM tokens WHERE account_id = ?").bind(account_id).execute(&mut *tx).await?;
		sqlx::query("INSERT INTO tokens (hash, account_id, created_at) VALUES (?, ?, ?)").bind(token_hash(&token)).bind(account_id).bind(now).execute(&mut *tx).await?;
		tx.commit().await?;
		Ok(token)
	}

	pub async fn revoke_tokens(&self, account_id: i64) -> Result<()> {
		sqlx::query("DELETE FROM tokens WHERE account_id = ?").bind(account_id).execute(&self.pool).await?;
		Ok(())
	}

	/// The account a panel token belongs to.
	pub async fn account_for_token(&self, token: &str) -> Result<Option<Account>> {
		let row = sqlx::query_as::<_, AccountRow>(select_accounts!(" FROM accounts WHERE id = (SELECT account_id FROM tokens WHERE hash = ?)"))
			.bind(token_hash(token))
			.fetch_optional(&self.pool)
			.await?;
		row.map(Account::try_from).transpose()
	}

	pub async fn store_routes(&self, account_id: i64, routes: &RouteSet, now: i64) -> Result<()> {
		let json = serde_json::to_string(routes).map_err(|error| RegistryError::Corrupt(error.to_string()))?;
		sqlx::query("INSERT INTO routes (account_id, route_set, updated_at) VALUES (?, ?, ?) ON CONFLICT (account_id) DO UPDATE SET route_set = excluded.route_set, updated_at = excluded.updated_at")
			.bind(account_id)
			.bind(json)
			.bind(now)
			.execute(&self.pool)
			.await?;
		Ok(())
	}

	pub async fn routes(&self, account_id: i64) -> Result<RouteSet> {
		let json = sqlx::query_scalar::<_, String>("SELECT route_set FROM routes WHERE account_id = ?").bind(account_id).fetch_optional(&self.pool).await?;
		json.map_or_else(|| Ok(RouteSet::default()), |json| parse_routes(&json))
	}

	/// Every account with the route set its panel last pushed, empty when it never pushed one.
	pub async fn accounts_with_routes(&self) -> Result<Vec<(Account, RouteSet)>> {
		let rows = sqlx::query_as::<_, RouteRow>(select_accounts!(", (SELECT route_set FROM routes WHERE routes.account_id = accounts.id) AS route_set FROM accounts ORDER BY slug"))
		.fetch_all(&self.pool)
		.await?;
		rows.into_iter()
			.map(|row| {
				let account = Account::try_from(row.account)?;
				let routes = row.route_set.as_deref().map_or_else(|| Ok(RouteSet::default()), parse_routes).unwrap_or_else(|error| {
					tracing::warn!(account = %account.slug, %error, "a stored route set could not be read, so the account routes no servers");
					RouteSet::default()
				});
				Ok((account, routes))
			})
			.collect()
	}
}

#[derive(sqlx::FromRow)]
struct RouteRow {
	#[sqlx(flatten)]
	account: AccountRow,
	route_set: Option<String>,
}

fn parse_routes(json: &str) -> Result<RouteSet> {
	serde_json::from_str(json).map_err(|error| RegistryError::Corrupt(format!("route set: {error}")))
}
