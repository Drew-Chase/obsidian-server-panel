//! Reads the summary a world keeps in `level.dat`. Every field is optional, because the layout changed across versions.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;
use serde::Deserialize;

use crate::model::LevelSummary;

pub(crate) const LEVEL_DAT: &str = "level.dat";
const READ_LIMIT: u64 = 16 << 20;

#[derive(Deserialize)]
struct LevelFile {
	#[serde(rename = "Data")]
	data: LevelData,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct LevelData {
	#[serde(rename = "LevelName")]
	level_name: Option<String>,
	#[serde(rename = "LastPlayed")]
	last_played: Option<i64>,
	#[serde(rename = "RandomSeed")]
	random_seed: Option<i64>,
	#[serde(rename = "WorldGenSettings")]
	world_gen: Option<WorldGen>,
	#[serde(rename = "Version")]
	version: Option<Version>,
	#[serde(rename = "GameType")]
	game_type: Option<i32>,
	hardcore: Option<i8>,
}

#[derive(Deserialize)]
struct WorldGen {
	seed: Option<i64>,
}

#[derive(Deserialize)]
struct Version {
	#[serde(rename = "Name")]
	name: Option<String>,
}

pub(crate) fn read(path: &Path) -> Option<LevelSummary> {
	let mut bytes = Vec::new();
	GzDecoder::new(File::open(path).ok()?).take(READ_LIMIT).read_to_end(&mut bytes).ok()?;
	parse(&bytes)
}

pub(crate) fn parse(nbt: &[u8]) -> Option<LevelSummary> {
	let data = fastnbt::from_bytes::<LevelFile>(nbt).ok()?.data;
	let seed = data.world_gen.and_then(|settings| settings.seed).or(data.random_seed);
	Some(LevelSummary {
		level_name: data.level_name,
		version: data.version.and_then(|version| version.name),
		seed: seed.map(|seed| seed.to_string()),
		last_played: data.last_played,
		game_mode: data.game_type.and_then(game_mode).map(str::to_owned),
		hardcore: data.hardcore.is_some_and(|flag| flag != 0),
	})
}

fn game_mode(id: i32) -> Option<&'static str> {
	match id {
		0 => Some("survival"),
		1 => Some("creative"),
		2 => Some("adventure"),
		3 => Some("spectator"),
		_ => None,
	}
}
