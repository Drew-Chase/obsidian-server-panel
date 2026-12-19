use std::io::BufReader;
use std::path::Path;

use obsidian_common::{CommonError, Result};
use serde_json::Value;
use zip::ZipArchive;

use crate::manager::DISABLED_SUFFIX;

pub(super) const PACK_MCMETA: &str = "pack.mcmeta";
const MCMETA_LIMIT: u64 = 1 << 20;

#[derive(Debug, Clone)]
pub(super) struct DiskPack {
	pub filename: String,
	pub folder: bool,
	pub renamed_off: bool,
	pub size: u64,
	pub description: Option<String>,
	pub pack_format: Option<i64>,
}

impl DiskPack {
	pub fn stem(&self) -> &str {
		self.filename.strip_suffix(DISABLED_SUFFIX).unwrap_or(&self.filename)
	}
}

pub(super) fn scan(datapacks: &Path) -> Result<Vec<DiskPack>> {
	let entries = match std::fs::read_dir(datapacks) {
		Ok(entries) => entries,
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
		Err(error) => return Err(error.into()),
	};
	let mut found = Vec::new();
	for entry in entries {
		let entry = entry?;
		let Ok(filename) = entry.file_name().into_string() else { continue };
		if filename.starts_with('.') {
			continue;
		}
		let renamed_off = filename.ends_with(DISABLED_SUFFIX);
		let stem = filename.strip_suffix(DISABLED_SUFFIX).unwrap_or(&filename);
		let kind = entry.file_type()?;
		let path = entry.path();
		let pack = if kind.is_dir() {
			read_folder(&path)
		} else if kind.is_file() && stem.to_ascii_lowercase().ends_with(".zip") {
			read_zip(&path, entry.metadata()?.len())
		} else {
			None
		};
		if let Some(mut pack) = pack {
			pack.filename = filename;
			pack.renamed_off = renamed_off;
			found.push(pack);
		}
	}
	found.sort_by_key(|pack| pack.stem().to_lowercase());
	Ok(found)
}

fn read_zip(path: &Path, size: u64) -> Option<DiskPack> {
	let mut archive = ZipArchive::new(BufReader::new(std::fs::File::open(path).ok()?)).ok()?;
	let mcmeta = mcmeta_of(&mut archive);
	Some(summary(false, size, mcmeta))
}

fn read_folder(path: &Path) -> Option<DiskPack> {
	let text = std::fs::read_to_string(path.join(PACK_MCMETA)).ok()?;
	Some(summary(true, folder_size(path), serde_json::from_str(&text).ok()))
}

fn summary(folder: bool, size: u64, mcmeta: Option<Value>) -> DiskPack {
	let pack = mcmeta.as_ref().and_then(|meta| meta.get("pack"));
	DiskPack {
		filename: String::new(),
		folder,
		renamed_off: false,
		size,
		description: pack.and_then(|pack| pack.get("description")).map(flatten_text).filter(|text| !text.is_empty()),
		pack_format: pack.and_then(|pack| pack.get("pack_format").or_else(|| pack.get("min_format"))).and_then(format_number),
	}
}

fn mcmeta_of<R: std::io::Read + std::io::Seek>(archive: &mut ZipArchive<R>) -> Option<Value> {
	let entry = archive.by_name(PACK_MCMETA).ok()?;
	if entry.size() > MCMETA_LIMIT {
		return None;
	}
	serde_json::from_reader(std::io::Read::take(entry, MCMETA_LIMIT)).ok()
}

pub(crate) fn require_pack(bytes: &[u8]) -> Result<()> {
	let mut archive = crate::archive::open(bytes)?;
	if archive.by_name(PACK_MCMETA).is_err() {
		return Err(CommonError::Invalid(
			"this file is not a data pack (pack.mcmeta is missing at the top of the zip)".into(),
		));
	}
	Ok(())
}

fn folder_size(path: &Path) -> u64 {
	let Ok(entries) = std::fs::read_dir(path) else { return 0 };
	entries
		.flatten()
		.map(|entry| match entry.file_type() {
			Ok(kind) if kind.is_dir() => folder_size(&entry.path()),
			Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |meta| meta.len()),
			_ => 0,
		})
		.sum()
}

fn format_number(value: &Value) -> Option<i64> {
	match value {
		Value::Number(number) => number.as_i64(),
		Value::Array(items) => items.first().and_then(Value::as_i64),
		_ => None,
	}
}

fn flatten_text(value: &Value) -> String {
	let mut text = String::new();
	collect_text(value, &mut text);
	strip_formatting(&text).trim().to_owned()
}

fn collect_text(value: &Value, out: &mut String) {
	match value {
		Value::String(text) => out.push_str(text),
		Value::Array(items) => items.iter().for_each(|item| collect_text(item, out)),
		Value::Object(map) => {
			if let Some(text) = map.get("text").or_else(|| map.get("translate")) {
				collect_text(text, out);
			}
			if let Some(extra) = map.get("extra") {
				collect_text(extra, out);
			}
		}
		_ => {}
	}
}

fn strip_formatting(text: &str) -> String {
	let mut out = String::with_capacity(text.len());
	let mut chars = text.chars();
	while let Some(ch) = chars.next() {
		if ch == '\u{a7}' {
			chars.next();
		} else {
			out.push(ch);
		}
	}
	out
}
