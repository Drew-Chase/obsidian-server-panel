use std::io::{Read, Seek};
use std::path::Path;

use obsidian_common::Result;
use obsidian_loaders::import::{BOOTSTRAP_SCRIPTS, installed_scripts, scan_script, scripts_digest, sha256_hex};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use zip::ZipArchive;

use crate::archive;

const SCRIPT_LIMIT: u64 = 4 << 20;
const TEXT_LIMIT: usize = 64 << 10;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScriptReport {
	pub digest: String,
	pub scripts: Vec<ScriptView>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ScriptView {
	pub name: String,
	pub platform: String,
	pub sha256: String,
	pub size: u64,
	pub text: String,
	pub truncated: bool,
	pub commands: Vec<String>,
	pub urls: Vec<String>,
	pub unpinned: bool,
}

pub fn zip_report<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<ScriptReport> {
	let root = archive::wrapper(zip);
	let scripts = BOOTSTRAP_SCRIPTS
		.into_iter()
		.filter_map(|name| archive::read(zip, &format!("{root}{name}"), SCRIPT_LIMIT).map(|content| (name.to_owned(), content)))
		.collect();
	build(scripts)
}

pub fn dir_report(dir: &Path) -> Result<Option<ScriptReport>> {
	let scripts = installed_scripts(dir)
		.into_iter()
		.map(|name| Ok((name.to_owned(), std::fs::read(dir.join(name))?)))
		.collect::<Result<Vec<_>>>()?;
	Ok(build(scripts))
}

/// A zip with an install script and nothing to launch the server with.
pub fn is_bootstrapper<R: Read + Seek>(zip: &ZipArchive<R>, report: Option<&ScriptReport>) -> bool {
	let root = archive::wrapper(zip);
	report.is_some() && !zip.file_names().any(|name| name.is_ok_and(|name| name.strip_prefix(root.as_str()).is_some_and(is_launch_file)))
}

fn is_launch_file(name: &str) -> bool {
	matches!(name, "server.jar" | "fabric-server-launch.jar" | "quilt-server-launch.jar")
		|| (name.starts_with("libraries/") && (name.ends_with("/unix_args.txt") || name.ends_with("/win_args.txt")))
}

fn build(scripts: Vec<(String, Vec<u8>)>) -> Option<ScriptReport> {
	if scripts.is_empty() {
		return None;
	}
	let hashes: Vec<String> = scripts.iter().map(|(_, bytes)| sha256_hex(bytes)).collect();
	let digest = scripts_digest(scripts.iter().zip(&hashes).map(|((name, _), hash)| (name.as_str(), hash.as_str())));
	let scripts = scripts
		.into_iter()
		.zip(hashes)
		.map(|((name, bytes), sha256)| view(name, bytes, sha256))
		.collect();
	Some(ScriptReport { digest, scripts })
}

fn view(name: String, bytes: Vec<u8>, sha256: String) -> ScriptView {
	let size = bytes.len() as u64;
	let text = String::from_utf8_lossy(&bytes);
	let scan = scan_script(&text);
	let truncated = text.len() > TEXT_LIMIT;
	let shown = if truncated { cut_at_char(&text, TEXT_LIMIT).to_owned() } else { text.to_string() };
	ScriptView {
		platform: if name.ends_with(".sh") { "unix" } else { "windows" }.to_owned(),
		name,
		sha256,
		size,
		text: shown,
		truncated,
		commands: scan.commands,
		urls: scan.urls,
		unpinned: scan.unpinned,
	}
}

fn cut_at_char(text: &str, limit: usize) -> &str {
	let mut end = limit;
	while !text.is_char_boundary(end) {
		end -= 1;
	}
	&text[..end]
}
