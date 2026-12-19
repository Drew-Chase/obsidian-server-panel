use bytesize::ByteSize;
use chrono::{DateTime, Utc};
use obsidian_common::InstanceId;
use serde::Serialize;

use crate::model::WebhookEvent;

#[derive(Debug, Clone)]
pub struct Notice {
	pub instance_id: InstanceId,
	pub event: WebhookEvent,
	pub at: DateTime<Utc>,
	pub detail: Detail,
}

#[derive(Debug, Clone, Default)]
pub enum Detail {
	#[default]
	None,
	Crash { hints: Vec<String> },
	Backup { label: String, size_bytes: u64, files: u64 },
	Failure { error: String },
	Player { name: String },
}

impl Notice {
	pub fn new(instance_id: InstanceId, event: WebhookEvent, detail: Detail) -> Self {
		Self { instance_id, event, at: Utc::now(), detail }
	}

	pub fn sample(instance_id: InstanceId, event: WebhookEvent) -> Self {
		let detail = match event {
			WebhookEvent::ServerStarted | WebhookEvent::ServerStopped => Detail::None,
			WebhookEvent::ServerCrashed => Detail::Crash {
				hints: vec!["The server ran out of memory. Give it more memory in Settings.".into()],
			},
			WebhookEvent::BackupFinished => Detail::Backup { label: "manual".into(), size_bytes: 1_288_490_189, files: 4213 },
			WebhookEvent::BackupFailed => Detail::Failure { error: "not enough free disk space".into() },
			WebhookEvent::PlayerJoined | WebhookEvent::PlayerLeft => Detail::Player { name: "Steve".into() },
		};
		Self::new(instance_id, event, detail)
	}
}

/// The values a template can use. Fields an event does not have are left out, so they render as nothing.
#[derive(Debug, Clone, Serialize)]
pub struct Context {
	pub server: String,
	pub server_id: InstanceId,
	pub event: &'static str,
	pub event_label: &'static str,
	pub time: String,
	pub url: String,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub hints: Vec<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub backup: Option<BackupFacts>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub error: Option<String>,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub player: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupFacts {
	pub label: String,
	pub size: String,
	pub size_bytes: u64,
	pub files: u64,
}

impl Context {
	pub fn new(notice: &Notice, server: &str, base_url: Option<&str>) -> Self {
		let mut context = Self {
			server: server.to_owned(),
			server_id: notice.instance_id,
			event: notice.event.as_str(),
			event_label: notice.event.label(),
			time: notice.at.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
			url: base_url.map(|base| format!("{}/instances/{}", base.trim_end_matches('/'), notice.instance_id)).unwrap_or_default(),
			hints: Vec::new(),
			backup: None,
			error: None,
			player: None,
		};
		match &notice.detail {
			Detail::None => {}
			Detail::Crash { hints } => context.hints.clone_from(hints),
			Detail::Backup { label, size_bytes, files } => {
				context.backup = Some(BackupFacts {
					label: label.clone(),
					size: ByteSize(*size_bytes).to_string(),
					size_bytes: *size_bytes,
					files: *files,
				});
			}
			Detail::Failure { error } => context.error = Some(error.clone()),
			Detail::Player { name } => context.player = Some(name.clone()),
		}
		context
	}
}
