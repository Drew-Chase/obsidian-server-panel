use std::collections::BTreeMap;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, InstanceId, Result, UserId};
use obsidian_db::Db;
use sqlx::{AssertSqlSafe, FromRow};

use crate::model::{Webhook, WebhookDelivery, WebhookDeliverySummary, WebhookEvent, WebhookFormat};
use crate::sender::Outcome;

/// History kept per webhook; older deliveries are dropped as new ones arrive.
const KEPT_DELIVERIES: i64 = 100;
const COLUMNS: &str = "w.id, w.instance_id, w.name, w.format, w.url_sealed, w.url_hint, w.events, w.templates, w.enabled, \
	w.allow_private, w.created_at, w.updated_at, \
	(SELECT d.ok FROM webhook_deliveries d WHERE d.webhook_id = w.id ORDER BY d.id DESC LIMIT 1) AS last_ok, \
	(SELECT d.created_at FROM webhook_deliveries d WHERE d.webhook_id = w.id ORDER BY d.id DESC LIMIT 1) AS last_at";

#[derive(Debug, Clone, FromRow)]
pub(crate) struct Row {
	pub id: i64,
	pub instance_id: InstanceId,
	pub name: String,
	pub format: String,
	pub url_sealed: String,
	pub url_hint: String,
	pub events: String,
	pub templates: String,
	pub enabled: bool,
	pub allow_private: bool,
	pub created_at: i64,
	pub updated_at: i64,
	pub last_ok: Option<bool>,
	pub last_at: Option<i64>,
}

/// A webhook as stored, with its address still sealed.
#[derive(Debug, Clone)]
pub(crate) struct Stored {
	pub view: Webhook,
	pub url_sealed: String,
}

impl TryFrom<Row> for Stored {
	type Error = CommonError;

	fn try_from(row: Row) -> Result<Self> {
		let format = WebhookFormat::from_str(&row.format).map_err(|_| CommonError::Other(format!("unknown webhook format {}", row.format)))?;
		let events: Vec<WebhookEvent> = serde_json::from_str(&row.events)?;
		let templates: BTreeMap<WebhookEvent, String> = serde_json::from_str(&row.templates)?;
		let last_delivery = row.last_ok.zip(row.last_at).map(|(ok, at)| WebhookDeliverySummary { ok, created_at: timestamp(at) });
		Ok(Self {
			url_sealed: row.url_sealed,
			view: Webhook {
				id: row.id,
				instance_id: row.instance_id,
				name: row.name,
				format,
				url_hint: row.url_hint,
				events,
				templates,
				enabled: row.enabled,
				private_allowed: row.allow_private,
				last_delivery,
				created_at: timestamp(row.created_at),
				updated_at: timestamp(row.updated_at),
			},
		})
	}
}

/// The fields written on create and update. The address is already sealed.
pub(crate) struct Fields<'a> {
	pub name: &'a str,
	pub format: WebhookFormat,
	pub url_sealed: &'a str,
	pub url_hint: &'a str,
	pub events: &'a [WebhookEvent],
	pub templates: &'a BTreeMap<WebhookEvent, String>,
	pub enabled: bool,
	pub allow_private: bool,
}

fn timestamp(seconds: i64) -> DateTime<Utc> {
	DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

#[derive(Clone)]
pub(crate) struct Store {
	db: Db,
}

impl Store {
	pub fn new(db: Db) -> Self {
		Self { db }
	}

	pub async fn list(&self, instance: InstanceId) -> Result<Vec<Stored>> {
		let rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM webhooks w WHERE w.instance_id = ? ORDER BY w.id")))
			.bind(instance)
			.fetch_all(self.db.pool())
			.await?;
		rows.into_iter().map(Stored::try_from).collect()
	}

	pub async fn get(&self, instance: InstanceId, id: i64) -> Result<Stored> {
		self.find(id)
			.await?
			.filter(|stored| stored.view.instance_id == instance)
			.ok_or_else(|| CommonError::NotFound(format!("webhook {id}")))
	}

	pub async fn find(&self, id: i64) -> Result<Option<Stored>> {
		let row: Option<Row> = sqlx::query_as(AssertSqlSafe(format!("SELECT {COLUMNS} FROM webhooks w WHERE w.id = ?")))
			.bind(id)
			.fetch_optional(self.db.pool())
			.await?;
		row.map(Stored::try_from).transpose()
	}

	/// Enabled webhooks of the server that want this event.
	pub async fn subscribed(&self, instance: InstanceId, event: WebhookEvent) -> Result<Vec<i64>> {
		let ids = sqlx::query_scalar(
			"SELECT w.id FROM webhooks w, json_each(w.events) e WHERE w.instance_id = ? AND w.enabled = 1 AND e.value = ? ORDER BY w.id",
		)
		.bind(instance)
		.bind(event.as_str())
		.fetch_all(self.db.pool())
		.await?;
		Ok(ids)
	}

	pub async fn count(&self, instance: InstanceId) -> Result<i64> {
		Ok(sqlx::query_scalar("SELECT COUNT(*) FROM webhooks WHERE instance_id = ?").bind(instance).fetch_one(self.db.pool()).await?)
	}

	pub async fn instance_name(&self, instance: InstanceId) -> Result<Option<String>> {
		Ok(sqlx::query_scalar("SELECT name FROM instances WHERE id = ?").bind(instance).fetch_optional(self.db.pool()).await?)
	}

	pub async fn insert(&self, instance: InstanceId, author: UserId, fields: &Fields<'_>) -> Result<i64> {
		Ok(sqlx::query_scalar(
			"INSERT INTO webhooks (instance_id, name, format, url_sealed, url_hint, events, templates, enabled, allow_private, created_by) \
			VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
		)
		.bind(instance)
		.bind(fields.name)
		.bind(fields.format.as_str())
		.bind(fields.url_sealed)
		.bind(fields.url_hint)
		.bind(serde_json::to_string(fields.events)?)
		.bind(serde_json::to_string(fields.templates)?)
		.bind(fields.enabled)
		.bind(fields.allow_private)
		.bind(author)
		.fetch_one(self.db.pool())
		.await?)
	}

	pub async fn update(&self, id: i64, fields: &Fields<'_>) -> Result<()> {
		sqlx::query(
			"UPDATE webhooks SET name = ?, format = ?, url_sealed = ?, url_hint = ?, events = ?, templates = ?, enabled = ?, \
			allow_private = ?, updated_at = unixepoch() WHERE id = ?",
		)
		.bind(fields.name)
		.bind(fields.format.as_str())
		.bind(fields.url_sealed)
		.bind(fields.url_hint)
		.bind(serde_json::to_string(fields.events)?)
		.bind(serde_json::to_string(fields.templates)?)
		.bind(fields.enabled)
		.bind(fields.allow_private)
		.bind(id)
		.execute(self.db.pool())
		.await?;
		Ok(())
	}

	pub async fn delete(&self, id: i64) -> Result<()> {
		sqlx::query("DELETE FROM webhooks WHERE id = ?").bind(id).execute(self.db.pool()).await?;
		Ok(())
	}

	pub async fn record(&self, webhook: i64, event: WebhookEvent, test: bool, message: &str, outcome: &Outcome) -> Result<WebhookDelivery> {
		let row: DeliveryRow = sqlx::query_as(
			"INSERT INTO webhook_deliveries (webhook_id, event, test, ok, status_code, error, attempts, duration_ms, message) \
			VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id, webhook_id, event, test, ok, status_code, error, attempts, duration_ms, \
			message, created_at",
		)
		.bind(webhook)
		.bind(event.as_str())
		.bind(test)
		.bind(outcome.ok)
		.bind(outcome.status_code)
		.bind(&outcome.error)
		.bind(outcome.attempts)
		.bind(i64::try_from(outcome.duration_ms).unwrap_or(i64::MAX))
		.bind(message)
		.fetch_one(self.db.pool())
		.await?;
		sqlx::query(
			"DELETE FROM webhook_deliveries WHERE webhook_id = ? AND id NOT IN \
			(SELECT id FROM webhook_deliveries WHERE webhook_id = ? ORDER BY id DESC LIMIT ?)",
		)
		.bind(webhook)
		.bind(webhook)
		.bind(KEPT_DELIVERIES)
		.execute(self.db.pool())
		.await?;
		row.try_into()
	}

	pub async fn deliveries(&self, webhook: i64, limit: i64) -> Result<Vec<WebhookDelivery>> {
		let rows: Vec<DeliveryRow> = sqlx::query_as(
			"SELECT id, webhook_id, event, test, ok, status_code, error, attempts, duration_ms, message, created_at \
			FROM webhook_deliveries WHERE webhook_id = ? ORDER BY id DESC LIMIT ?",
		)
		.bind(webhook)
		.bind(limit)
		.fetch_all(self.db.pool())
		.await?;
		rows.into_iter().map(WebhookDelivery::try_from).collect()
	}
}

#[derive(Debug, FromRow)]
struct DeliveryRow {
	id: i64,
	webhook_id: i64,
	event: String,
	test: bool,
	ok: bool,
	status_code: Option<i64>,
	error: Option<String>,
	attempts: i64,
	duration_ms: i64,
	message: Option<String>,
	created_at: i64,
}

impl TryFrom<DeliveryRow> for WebhookDelivery {
	type Error = CommonError;

	fn try_from(row: DeliveryRow) -> Result<Self> {
		Ok(Self {
			id: row.id,
			webhook_id: row.webhook_id,
			event: WebhookEvent::from_str(&row.event).map_err(|_| CommonError::Other(format!("unknown webhook event {}", row.event)))?,
			test: row.test,
			ok: row.ok,
			status_code: row.status_code.and_then(|code| u16::try_from(code).ok()),
			error: row.error,
			attempts: u32::try_from(row.attempts).unwrap_or_default(),
			duration_ms: u64::try_from(row.duration_ms).unwrap_or_default(),
			message: row.message,
			created_at: timestamp(row.created_at),
		})
	}
}
