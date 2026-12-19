use obsidian_common::{InstanceId, Result};
use sqlx::{SqliteConnection, SqlitePool};

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct LinkRow {
	pub proxy_id: InstanceId,
	pub server_id: InstanceId,
	pub name: String,
	pub fallback: bool,
	pub previous_online_mode: Option<String>,
	pub previous_server_ip: Option<String>,
}

macro_rules! link_select {
	($rest:literal) => {
		concat!("SELECT proxy_id, server_id, name, fallback, previous_online_mode, previous_server_ip FROM proxy_links ", $rest)
	};
}

pub(crate) async fn links(pool: &SqlitePool, proxy_id: InstanceId) -> Result<Vec<LinkRow>> {
	Ok(sqlx::query_as(link_select!("WHERE proxy_id = ? ORDER BY position, server_id"))
		.bind(proxy_id)
		.fetch_all(pool)
		.await?)
}

pub(crate) async fn link_of_server(pool: &SqlitePool, server_id: InstanceId) -> Result<Option<LinkRow>> {
	Ok(sqlx::query_as(link_select!("WHERE server_id = ?"))
		.bind(server_id)
		.fetch_optional(pool)
		.await?)
}

pub(crate) async fn replace(conn: &mut SqliteConnection, proxy_id: InstanceId, links: &[LinkRow]) -> Result<()> {
	sqlx::query("DELETE FROM proxy_links WHERE proxy_id = ?").bind(proxy_id).execute(&mut *conn).await?;
	for (position, link) in links.iter().enumerate() {
		sqlx::query(
			"INSERT INTO proxy_links (proxy_id, server_id, name, position, fallback, previous_online_mode, previous_server_ip) \
			 VALUES (?, ?, ?, ?, ?, ?, ?)",
		)
		.bind(proxy_id)
		.bind(link.server_id)
		.bind(&link.name)
		.bind(position as i64)
		.bind(link.fallback)
		.bind(&link.previous_online_mode)
		.bind(&link.previous_server_ip)
		.execute(&mut *conn)
		.await?;
	}
	Ok(())
}
