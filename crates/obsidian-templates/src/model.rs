use chrono::{DateTime, Utc};
use obsidian_common::{CommonError, Result, UserId};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const MAX_NAME_CHARS: usize = 64;
const MAX_DESCRIPTION_CHARS: usize = 500;

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CloneRequest {
	pub name: String,
	/// Copy the worlds too. Without them the clone generates a new world on its first start.
	#[serde(default = "yes")]
	pub include_world: bool,
	pub accept_eula: bool,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct SaveTemplateRequest {
	pub name: String,
	#[serde(default)]
	pub description: String,
	#[serde(default)]
	pub include_world: bool,
	/// Every user of the panel can create servers from a shared template. Otherwise only its creator and
	/// administrators see it.
	#[serde(default)]
	pub shared: bool,
}

#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct UpdateTemplateRequest {
	pub name: Option<String>,
	pub description: Option<String>,
	pub shared: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct CreateFromTemplateRequest {
	pub name: String,
	/// The game port. The next free port is used when this is left out.
	#[serde(default)]
	pub port: Option<u16>,
	pub accept_eula: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Template {
	pub id: i64,
	pub name: String,
	pub description: String,
	pub shared: bool,
	pub created_by: Option<UserId>,
	pub creator_name: Option<String>,
	/// The name of the server the template was saved from.
	pub source_name: String,
	pub loader: String,
	pub mc_version: String,
	pub loader_version: Option<String>,
	pub memory_min_mb: u32,
	pub memory_max_mb: u32,
	pub includes_world: bool,
	pub file_count: u64,
	pub size_bytes: u64,
	pub content_count: u64,
	pub created_at: DateTime<Utc>,
	/// Whether the caller may rename, share or delete it.
	pub can_manage: bool,
	/// False when the template's files are missing from the backup folder, for example after it moved without them.
	pub available: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct TemplateList {
	pub templates: Vec<Template>,
	/// Space every template takes in the backup folder, after deduplication. Shown to administrators only.
	pub stored_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct CopyStarted {
	pub task_id: u64,
}

fn yes() -> bool {
	true
}

pub(crate) fn clean_name(name: &str) -> Result<String> {
	let name = name.trim();
	if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
		return Err(CommonError::Invalid(format!("a name must be 1 to {MAX_NAME_CHARS} characters")));
	}
	Ok(name.to_owned())
}

pub(crate) fn clean_description(description: &str) -> Result<String> {
	let description = description.trim();
	if description.chars().count() > MAX_DESCRIPTION_CHARS {
		return Err(CommonError::Invalid(format!("a description has at most {MAX_DESCRIPTION_CHARS} characters")));
	}
	Ok(description.to_owned())
}

pub(crate) fn require_eula(accepted: bool) -> Result<()> {
	if accepted {
		Ok(())
	} else {
		Err(CommonError::Invalid("the Minecraft EULA must be accepted to create a server".into()))
	}
}
