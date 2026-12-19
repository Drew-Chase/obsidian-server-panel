use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use obsidian_common::InstanceId;
use serde::{Deserialize, Serialize};
use strum::{EnumIter, EnumString, IntoEnumIterator, IntoStaticStr};
use utoipa::ToSchema;

pub const MAX_NAME_CHARS: usize = 64;
pub const MAX_URL_CHARS: usize = 2048;
pub const MAX_TEMPLATE_CHARS: usize = 2000;
pub const MAX_WEBHOOKS_PER_INSTANCE: i64 = 25;

#[derive(
	Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, EnumString, IntoStaticStr, EnumIter,
)]
pub enum WebhookEvent {
	#[serde(rename = "server.started")]
	#[strum(serialize = "server.started")]
	ServerStarted,
	#[serde(rename = "server.stopped")]
	#[strum(serialize = "server.stopped")]
	ServerStopped,
	#[serde(rename = "server.crashed")]
	#[strum(serialize = "server.crashed")]
	ServerCrashed,
	#[serde(rename = "backup.finished")]
	#[strum(serialize = "backup.finished")]
	BackupFinished,
	#[serde(rename = "backup.failed")]
	#[strum(serialize = "backup.failed")]
	BackupFailed,
	#[serde(rename = "player.joined")]
	#[strum(serialize = "player.joined")]
	PlayerJoined,
	#[serde(rename = "player.left")]
	#[strum(serialize = "player.left")]
	PlayerLeft,
}

impl WebhookEvent {
	pub fn as_str(self) -> &'static str {
		self.into()
	}

	pub fn label(self) -> &'static str {
		match self {
			Self::ServerStarted => "Server started",
			Self::ServerStopped => "Server stopped",
			Self::ServerCrashed => "Server crashed",
			Self::BackupFinished => "Backup finished",
			Self::BackupFailed => "Backup failed",
			Self::PlayerJoined => "Player joined",
			Self::PlayerLeft => "Player left",
		}
	}

	pub fn default_template(self) -> &'static str {
		match self {
			Self::ServerStarted => "**{{ server }}** is online.",
			Self::ServerStopped => "**{{ server }}** stopped.",
			Self::ServerCrashed => "**{{ server }}** crashed.{% for hint in hints %}\n- {{ hint }}{% endfor %}",
			Self::BackupFinished => "Backup of **{{ server }}** finished: {{ backup.files }} files, {{ backup.size }}.",
			Self::BackupFailed => "Backup of **{{ server }}** failed: {{ error }}",
			Self::PlayerJoined => "**{{ player }}** joined {{ server }}.",
			Self::PlayerLeft => "**{{ player }}** left {{ server }}.",
		}
	}

	pub fn variables(self) -> &'static [&'static str] {
		const COMMON: [&str; 5] = ["server", "server_id", "event", "time", "url"];
		match self {
			Self::ServerStarted | Self::ServerStopped => &COMMON,
			Self::ServerCrashed => &["server", "server_id", "event", "time", "url", "hints"],
			Self::BackupFinished => &["server", "server_id", "event", "time", "url", "backup.label", "backup.size", "backup.files"],
			Self::BackupFailed => &["server", "server_id", "event", "time", "url", "error"],
			Self::PlayerJoined | Self::PlayerLeft => &["server", "server_id", "event", "time", "url", "player"],
		}
	}

	pub fn color(self) -> u32 {
		const GREEN: u32 = 0x4A_DE80;
		const AMBER: u32 = 0xFF_B545;
		const RED: u32 = 0xFF_5A7A;
		const PURPLE: u32 = 0xB2_4BFF;
		match self {
			Self::ServerStarted | Self::BackupFinished => GREEN,
			Self::ServerStopped => AMBER,
			Self::ServerCrashed | Self::BackupFailed => RED,
			Self::PlayerJoined | Self::PlayerLeft => PURPLE,
		}
	}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, EnumString, IntoStaticStr, EnumIter)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum WebhookFormat {
	Discord,
	Slack,
	Teams,
	Mattermost,
	Json,
}

impl WebhookFormat {
	pub fn as_str(self) -> &'static str {
		self.into()
	}
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Webhook {
	pub id: i64,
	pub instance_id: InstanceId,
	pub name: String,
	pub format: WebhookFormat,
	/// The address with its secret parts hidden. The full address is never sent back.
	pub url_hint: String,
	pub events: Vec<WebhookEvent>,
	/// Custom message templates by event. Events without one use the default template.
	pub templates: BTreeMap<WebhookEvent, String>,
	pub enabled: bool,
	/// An administrator saved the address, so it may point at a private network.
	pub private_allowed: bool,
	pub last_delivery: Option<WebhookDeliverySummary>,
	pub created_at: DateTime<Utc>,
	pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookDeliverySummary {
	pub ok: bool,
	pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct NewWebhook {
	pub name: String,
	pub format: WebhookFormat,
	pub url: String,
	pub events: Vec<WebhookEvent>,
	#[serde(default)]
	pub templates: BTreeMap<WebhookEvent, String>,
	#[serde(default = "enabled_by_default")]
	pub enabled: bool,
}

fn enabled_by_default() -> bool {
	true
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct WebhookPatch {
	pub name: Option<String>,
	pub format: Option<WebhookFormat>,
	/// A new address. Leave it out to keep the saved one.
	pub url: Option<String>,
	pub events: Option<Vec<WebhookEvent>>,
	pub templates: Option<BTreeMap<WebhookEvent, String>>,
	pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookDelivery {
	pub id: i64,
	pub webhook_id: i64,
	pub event: WebhookEvent,
	pub test: bool,
	pub ok: bool,
	pub status_code: Option<u16>,
	pub error: Option<String>,
	pub attempts: u32,
	pub duration_ms: u64,
	/// The rendered message that was sent.
	pub message: Option<String>,
	pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct WebhookTestRequest {
	/// The event whose template is sent with sample values. Defaults to the first subscribed event.
	pub event: Option<WebhookEvent>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookEventInfo {
	pub event: WebhookEvent,
	pub label: &'static str,
	pub default_template: &'static str,
	pub variables: &'static [&'static str],
}

pub fn event_catalog() -> Vec<WebhookEventInfo> {
	WebhookEvent::iter()
		.map(|event| WebhookEventInfo {
			event,
			label: event.label(),
			default_template: event.default_template(),
			variables: event.variables(),
		})
		.collect()
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct WebhookPreviewRequest {
	pub event: WebhookEvent,
	/// The template to try. Leave it out to preview the default one.
	pub template: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct WebhookPreview {
	/// The template rendered with sample values.
	pub message: String,
}
