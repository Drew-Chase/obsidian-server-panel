use std::io::{Read, Seek};
use std::path::Path;

use serde_json::Value;
use zip::ZipArchive;

use crate::archive;

const MAX_ICON_BYTES: u64 = 1 << 20;

pub fn extract(jar: &[u8]) -> Option<Vec<u8>> {
	from_archive(archive::open(jar).ok()?)
}

pub fn extract_file(jar: &Path) -> Option<Vec<u8>> {
	from_archive(archive::open_file(jar).ok()?)
}

fn from_archive<R: Read + Seek>(mut archive: ZipArchive<R>) -> Option<Vec<u8>> {
	let path = icon_path(&mut archive)?;
	archive::read(&mut archive, path.trim_start_matches('/'), MAX_ICON_BYTES)
}

pub fn mime(bytes: &[u8]) -> &'static str {
	match bytes {
		[0x89, b'P', b'N', b'G', ..] => "image/png",
		[0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
		[b'G', b'I', b'F', b'8', ..] => "image/gif",
		[b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
		_ => "application/octet-stream",
	}
}

fn icon_path<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Option<String> {
	if let Some(text) = archive::read_text(archive, "fabric.mod.json") {
		let json: Value = serde_json::from_str(&text).ok()?;
		return largest_icon(json.get("icon")?);
	}
	if let Some(text) = archive::read_text(archive, "quilt.mod.json") {
		let json: Value = serde_json::from_str(&text).ok()?;
		return largest_icon(json.pointer("/quilt_loader/metadata/icon")?);
	}
	["META-INF/neoforge.mods.toml", "META-INF/mods.toml"]
		.into_iter()
		.find_map(|name| {
			let table: toml::Table = toml::from_str(&archive::read_text(archive, name)?).ok()?;
			table.get("logoFile")?.as_str().map(str::to_owned)
		})
}

fn largest_icon(value: &Value) -> Option<String> {
	match value {
		Value::String(path) => Some(path.clone()),
		Value::Object(sizes) => sizes
			.iter()
			.filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
			.max_by_key(|(size, _)| *size)
			.map(|(_, path)| path.to_owned()),
		_ => None,
	}
}
