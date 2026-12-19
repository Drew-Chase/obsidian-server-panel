use chrono::DateTime;
use obsidian_common::{InstanceId, UserId};
use serde::{Deserialize, Serialize, Serializer};
use sqlx::FromRow;
use utoipa::{IntoParams, ToSchema};

use crate::action::{Action, Source, category_of};

pub const RETENTION_KEY: &str = "activity_retention_days";
pub const DEFAULT_RETENTION_DAYS: u32 = 90;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const DEFAULT_PAGE_SIZE: u32 = 50;
pub const MAX_PAGE_SIZE: u32 = 200;
const MAX_TEXT_CHARS: usize = 1024;

#[derive(Debug, Clone, Default)]
pub struct Actor {
	pub user_id: Option<UserId>,
	pub username: Option<String>,
	pub source: Source,
	pub ip: Option<String>,
}

impl Actor {
	pub fn user(id: UserId, username: impl Into<String>, source: Source, ip: Option<String>) -> Self {
		Self { user_id: Some(id), username: Some(username.into()), source, ip }
	}

	pub fn schedule() -> Self {
		Self { source: Source::Schedule, ..Self::default() }
	}

	pub fn system() -> Self {
		Self { source: Source::System, ..Self::default() }
	}
}

#[derive(Debug, Clone)]
pub struct NewActivity {
	pub instance_id: Option<InstanceId>,
	pub instance_name: Option<String>,
	pub actor: Actor,
	pub action: Action,
	pub target: Option<String>,
	pub details: Option<String>,
}

impl NewActivity {
	pub fn new(instance_id: InstanceId, actor: Actor, action: Action) -> Self {
		Self { instance_id: Some(instance_id), instance_name: None, actor, action, target: None, details: None }
	}

	/// For servers that no longer exist, such as a deletion, so only the name is kept.
	pub fn detached(instance_name: impl Into<String>, actor: Actor, action: Action) -> Self {
		Self { instance_id: None, instance_name: Some(instance_name.into()), actor, action, target: None, details: None }
	}

	pub fn target(mut self, target: impl Into<String>) -> Self {
		self.target = Some(clip(target.into()));
		self
	}

	pub fn details(mut self, details: impl Into<String>) -> Self {
		let details = details.into();
		self.details = (!details.is_empty()).then(|| clip(details));
		self
	}
}

fn clip(mut text: String) -> String {
	if let Some((cut, _)) = text.char_indices().nth(MAX_TEXT_CHARS) {
		text.truncate(cut);
		text.push('…');
	}
	text
}

#[derive(Debug, Clone, Serialize, FromRow, ToSchema)]
pub struct ActivityEntry {
	pub id: i64,
	pub instance_id: Option<InstanceId>,
	/// The server's current name, or its name when the entry was written if it has since been deleted.
	pub instance_name: Option<String>,
	pub user_id: Option<UserId>,
	/// Kept after the account is deleted.
	pub username: Option<String>,
	/// `panel`, `api`, `sftp`, `schedule` or `system`.
	pub source: String,
	/// Shown to administrators, and to members only on their own entries.
	pub ip: Option<String>,
	/// `group.verb`, for example `power.start` or `files.delete`.
	pub action: String,
	pub target: Option<String>,
	pub details: Option<String>,
	#[serde(serialize_with = "rfc3339")]
	#[schema(value_type = String)]
	pub created_at: i64,
}

impl ActivityEntry {
	pub fn category(&self) -> &str {
		category_of(&self.action)
	}
}

fn rfc3339<S: Serializer>(timestamp: &i64, serializer: S) -> Result<S::Ok, S::Error> {
	let value = DateTime::from_timestamp(*timestamp, 0).unwrap_or_default().to_rfc3339();
	serializer.serialize_str(&value)
}

#[derive(Debug, Clone, Default, Deserialize, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
pub struct ActivityFilter {
	/// Only this server. Ignored on the per-server route, which always filters by its own server.
	pub instance_id: Option<InstanceId>,
	pub user_id: Option<UserId>,
	/// Action group, such as `power`, `files` or `members`.
	pub category: Option<String>,
	/// Exact action, such as `files.delete`.
	pub action: Option<String>,
	pub source: Option<Source>,
	/// Case-insensitive match on the target, details or username.
	pub search: Option<String>,
	/// Unix seconds, inclusive.
	pub since: Option<i64>,
	/// Unix seconds, exclusive.
	pub until: Option<i64>,
	/// Return entries older than this id, from `next_cursor` of the previous page.
	pub before: Option<i64>,
	/// Between 1 and 200. Defaults to 50.
	pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActivityPage {
	pub entries: Vec<ActivityEntry>,
	/// Pass as `before` for the next page. Absent on the last page.
	pub next_cursor: Option<i64>,
}

#[derive(Debug, Clone, Serialize, FromRow, ToSchema)]
pub struct ActivityActor {
	pub user_id: UserId,
	pub username: String,
}
