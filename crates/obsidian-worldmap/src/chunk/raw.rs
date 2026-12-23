//! The chunk NBT as the game writes it, across the layouts of 1.13 to 26.x.

use std::collections::BTreeMap;

use fastnbt::{ByteArray, LongArray, Value};
use serde::Deserialize;

use super::BlockState;

#[derive(Deserialize)]
pub(super) struct RawChunk {
	#[serde(rename = "DataVersion", default)]
	pub data_version: i32,
	#[serde(rename = "xPos", default)]
	pub x_pos: Option<i32>,
	#[serde(rename = "zPos", default)]
	pub z_pos: Option<i32>,
	/// 26.x writes `status`, 1.18 to 1.21 `Status`.
	#[serde(rename = "Status", alias = "status", default)]
	pub status: Option<String>,
	#[serde(default)]
	pub sections: Option<Vec<RawSection>>,
	#[serde(default)]
	pub block_entities: Vec<RawBlockEntity>,
	#[serde(rename = "Level", default)]
	pub level: Option<RawLevel>,
}

/// Chunks from 1.13 to 1.17 nest everything under `Level`.
#[derive(Deserialize)]
pub(super) struct RawLevel {
	#[serde(rename = "xPos", default)]
	pub x_pos: Option<i32>,
	#[serde(rename = "zPos", default)]
	pub z_pos: Option<i32>,
	#[serde(rename = "Status", default)]
	pub status: Option<String>,
	#[serde(rename = "Sections", default)]
	pub sections: Vec<RawSection>,
	#[serde(rename = "TileEntities", default)]
	pub block_entities: Vec<RawBlockEntity>,
}

#[derive(Deserialize)]
pub(super) struct RawBlockEntity {
	#[serde(default)]
	pub id: String,
	#[serde(default)]
	pub x: i32,
	#[serde(default)]
	pub y: i32,
	#[serde(default)]
	pub z: i32,
	#[serde(rename = "CustomName", default)]
	pub custom_name: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct RawSection {
	#[serde(rename = "Y")]
	pub y: i8,
	/// 1.18 and later.
	#[serde(default)]
	pub block_states: Option<RawContainer>,
	#[serde(default)]
	pub biomes: Option<RawBiomes>,
	/// 1.13 to 1.17 keep the palette and packed data beside `Y`.
	#[serde(rename = "Palette", default)]
	pub palette: Option<Vec<RawBlockState>>,
	#[serde(rename = "BlockStates", default)]
	pub packed: Option<LongArray>,
	#[serde(rename = "SkyLight", default)]
	pub sky_light: Option<ByteArray>,
	#[serde(rename = "BlockLight", default)]
	pub block_light: Option<ByteArray>,
}

#[derive(Deserialize)]
pub(super) struct RawContainer {
	pub palette: Vec<RawBlockState>,
	#[serde(default)]
	pub data: Option<LongArray>,
}

#[derive(Deserialize)]
pub(super) struct RawBiomes {
	pub palette: Vec<String>,
	#[serde(default)]
	pub data: Option<LongArray>,
}

/// Palette entries come in four shapes: a bare name, a `{"": name}` wrapper, 26.x's `{id, properties}`
/// compound, and the classic `{Name, Properties}` compound used from 1.13 to 1.21.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum RawBlockState {
	Name(String),
	Anonymous {
		#[serde(rename = "")]
		name: String,
	},
	Compact {
		id: String,
		#[serde(default)]
		properties: BTreeMap<String, String>,
	},
	Classic {
		#[serde(rename = "Name")]
		name: String,
		#[serde(rename = "Properties", default)]
		properties: BTreeMap<String, String>,
	},
}

impl RawBlockState {
	pub(super) fn into_block_state(self) -> BlockState {
		let (name, properties) = match self {
			Self::Name(name) | Self::Anonymous { name } => (name, BTreeMap::new()),
			Self::Compact { id: name, properties } | Self::Classic { name, properties } => (name, properties),
		};
		BlockState { name, properties }
	}
}

/// Whether the game finished generating a chunk. Earlier stages hold raw terrain without light, which the game never shows.
/// Chunks from before the status existed are complete.
pub(super) fn is_generated(status: Option<&str>) -> bool {
	status.is_none_or(|status| matches!(status.trim_start_matches("minecraft:"), "full" | "fullchunk" | "postprocessed"))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_finished_chunks_count_as_generated() {
		assert!(is_generated(None));
		assert!(is_generated(Some("minecraft:full")));
		assert!(is_generated(Some("full")));
		assert!(is_generated(Some("postprocessed")));
		assert!(!is_generated(Some("minecraft:features")));
		assert!(!is_generated(Some("structure_starts")));
		assert!(!is_generated(Some("empty")));
	}
}
