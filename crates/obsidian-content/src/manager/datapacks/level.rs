use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use fastnbt::Value;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use obsidian_common::{CommonError, Result};

pub(super) const LEVEL_DAT: &str = "level.dat";
const LEVEL_DAT_OLD: &str = "level.dat_old";
const PACK_PREFIX: &str = "file/";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct PackLists {
	pub enabled: Vec<String>,
	pub disabled: Vec<String>,
}

impl PackLists {
	pub fn pack_id(filename: &str) -> String {
		format!("{PACK_PREFIX}{filename}")
	}

	pub fn is_disabled(&self, id: &str) -> bool {
		self.disabled.iter().any(|entry| entry == id)
	}

	pub fn forget(&mut self, id: &str) {
		self.enabled.retain(|entry| entry != id);
		self.disabled.retain(|entry| entry != id);
	}

	pub fn enable(&mut self, id: &str) {
		self.disabled.retain(|entry| entry != id);
		if !self.enabled.iter().any(|entry| entry == id) {
			self.enabled.push(id.to_owned());
		}
	}

	pub fn disable(&mut self, id: &str) {
		self.enabled.retain(|entry| entry != id);
		if !self.is_disabled(id) {
			self.disabled.push(id.to_owned());
		}
	}

	/// `ids` runs from the lowest to the highest priority and holds exactly the file packs that stay enabled.
	/// Built-in packs keep their slots; only the `file/` slots are refilled.
	pub fn arrange(&mut self, ids: &[String]) {
		self.enabled.retain(|entry| !entry.starts_with(PACK_PREFIX) || ids.contains(entry));
		for id in ids {
			if !self.enabled.contains(id) {
				self.enabled.push(id.clone());
			}
		}
		let mut next = ids.iter();
		for entry in &mut self.enabled {
			if entry.starts_with(PACK_PREFIX) && let Some(id) = next.next() {
				entry.clone_from(id);
			}
		}
	}
}

pub(super) fn read(dir: &Path) -> Result<Option<PackLists>> {
	let bytes = match std::fs::read(dir.join(LEVEL_DAT)) {
		Ok(bytes) => bytes,
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
		Err(error) => return Err(error.into()),
	};
	let root = parse(&bytes)?;
	Ok(data_packs(&root).map(|packs| PackLists {
		enabled: strings(packs.get("Enabled")),
		disabled: strings(packs.get("Disabled")),
	}))
}

pub(super) fn update(dir: &Path, change: impl FnOnce(&mut PackLists)) -> Result<()> {
	let path = dir.join(LEVEL_DAT);
	let original = std::fs::read(&path)?;
	let mut root = parse(&original)?;
	let Value::Compound(top) = &mut root else {
		return Err(invalid());
	};
	let Some(Value::Compound(data)) = top.get_mut("Data") else {
		return Err(invalid());
	};
	let packs = match data.entry("DataPacks".to_owned()).or_insert_with(|| Value::Compound(HashMap::new())) {
		Value::Compound(packs) => packs,
		_ => return Err(invalid()),
	};
	let mut lists = PackLists {
		enabled: strings(packs.get("Enabled")),
		disabled: strings(packs.get("Disabled")),
	};
	change(&mut lists);
	packs.insert("Enabled".to_owned(), string_list(lists.enabled));
	packs.insert("Disabled".to_owned(), string_list(lists.disabled));

	let encoded = encode(&root)?;
	if parse(&encoded)? != root {
		return Err(CommonError::Other("level.dat did not survive a rewrite unchanged, so it was left alone".into()));
	}
	let staged = dir.join("level.dat.obsidian");
	std::fs::write(&staged, &encoded)?;
	let swapped = std::fs::copy(&path, dir.join(LEVEL_DAT_OLD)).and_then(|_| std::fs::rename(&staged, &path));
	if let Err(error) = swapped {
		let _ = std::fs::remove_file(&staged);
		return Err(error.into());
	}
	Ok(())
}

fn parse(bytes: &[u8]) -> Result<Value> {
	let mut raw = Vec::new();
	GzDecoder::new(bytes)
		.read_to_end(&mut raw)
		.map_err(|error| CommonError::Invalid(format!("level.dat is not gzip data: {error}")))?;
	fastnbt::from_bytes(&raw).map_err(|error| CommonError::Invalid(format!("level.dat is not valid NBT: {error}")))
}

fn encode(root: &Value) -> Result<Vec<u8>> {
	let raw = fastnbt::to_bytes(root).map_err(|error| CommonError::Other(format!("level.dat could not be encoded: {error}")))?;
	let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
	encoder.write_all(&raw)?;
	Ok(encoder.finish()?)
}

fn data_packs(root: &Value) -> Option<&HashMap<String, Value>> {
	let Value::Compound(top) = root else { return None };
	let Some(Value::Compound(data)) = top.get("Data") else { return None };
	match data.get("DataPacks") {
		Some(Value::Compound(packs)) => Some(packs),
		_ => None,
	}
}

fn strings(value: Option<&Value>) -> Vec<String> {
	match value {
		Some(Value::List(items)) => items
			.iter()
			.filter_map(|item| match item {
				Value::String(text) => Some(text.clone()),
				_ => None,
			})
			.collect(),
		_ => Vec::new(),
	}
}

fn string_list(items: Vec<String>) -> Value {
	Value::List(items.into_iter().map(Value::String).collect())
}

fn invalid() -> CommonError {
	CommonError::Invalid("level.dat has an unexpected layout".into())
}
