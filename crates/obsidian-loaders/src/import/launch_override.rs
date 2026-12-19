use std::path::Path;

use obsidian_common::Result;
use serde::{Deserialize, Serialize};

use crate::LaunchSpec;

const OVERRIDE_FILE: &str = "import.json";

#[derive(Serialize, Deserialize)]
struct LaunchOverride {
	args: Vec<String>,
}

pub async fn write_launch_override(dir: &Path, args: &[String]) -> Result<()> {
	let body = serde_json::to_vec_pretty(&LaunchOverride { args: args.to_vec() })?;
	tokio::fs::write(dir.join(OVERRIDE_FILE), body).await?;
	Ok(())
}

pub async fn read_launch_override(dir: &Path) -> Result<Option<LaunchSpec>> {
	let Ok(bytes) = tokio::fs::read(dir.join(OVERRIDE_FILE)).await else {
		return Ok(None);
	};
	let file: LaunchOverride = serde_json::from_slice(&bytes)?;
	Ok(Some(LaunchSpec { program: None, args: file.args }))
}
