use std::path::Path;

use obsidian_common::{CommonError, Result};

const PREFIX: &str = "ftb-server-installer";

#[derive(Debug, PartialEq, Eq)]
pub struct FtbInstaller {
	pub file: String,
	pub pack: String,
	pub version: String,
}

pub fn find_installer(dir: &Path, script_text: &str) -> Result<Option<FtbInstaller>> {
	for entry in std::fs::read_dir(dir)? {
		let entry = entry?;
		let file = entry.file_name().to_string_lossy().into_owned();
		let lower = file.to_ascii_lowercase();
		if !lower.starts_with(PREFIX) || lower.ends_with(".sha256") || !entry.path().is_file() {
			continue;
		}
		let Some((pack, version)) = ids_from_name(&file).or_else(|| ids_from_script(script_text)) else {
			return Err(CommonError::Invalid(format!("cannot tell which FTB pack {file} installs")));
		};
		return Ok(Some(FtbInstaller { file, pack, version }));
	}
	Ok(None)
}

pub fn args(installer: &FtbInstaller, dir: &Path) -> Vec<String> {
	let mut args = vec![
		"-pack".to_owned(),
		installer.pack.clone(),
		"-version".to_owned(),
		installer.version.clone(),
		"-dir".to_owned(),
		dir.to_string_lossy().into_owned(),
	];
	args.extend(["-auto", "-force", "-no-java", "-no-colours"].map(str::to_owned));
	args
}

pub fn ids_from_name(file: &str) -> Option<(String, String)> {
	let stem = file.strip_suffix(".exe").unwrap_or(file);
	let (pack, version) = stem.strip_prefix(PREFIX)?.strip_prefix('_')?.split_once('_')?;
	(is_digits(pack) && is_digits(version)).then(|| (pack.to_owned(), version.to_owned()))
}

pub fn ids_from_script(text: &str) -> Option<(String, String)> {
	let mut pack = None;
	let mut version = None;
	for line in text.lines() {
		pack = pack.or_else(|| assignment(line, &["pack_id=", "packId="]));
		version = version.or_else(|| assignment(line, &["version_id=", "packVersion="]));
	}
	Some((pack?, version?))
}

fn assignment(line: &str, keys: &[&str]) -> Option<String> {
	let line = line.trim().trim_start_matches("set ");
	keys.iter().find_map(|key| {
		let value = line.split_once(*key)?.1;
		let digits: String = value
			.trim_start_matches(['"', '\''])
			.chars()
			.take_while(char::is_ascii_digit)
			.collect();
		(!digits.is_empty()).then_some(digits)
	})
}

fn is_digits(value: &str) -> bool {
	!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}
