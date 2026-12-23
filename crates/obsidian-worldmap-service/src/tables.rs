//! The state, block and biome tables of one dimension while a render runs. Regions drawn on several threads add to them, and
//! they are written before any pack that names a new id is put in place.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use obsidian_common::Result;
use obsidian_worldmap::atlas::Atlas;
use obsidian_worldmap::atomic;
use obsidian_worldmap::render::Pack;
use obsidian_worldmap::structure::{BiomeTable, Lighting, SharedTables, StateTable, lighting};
use serde::Deserialize;

use crate::job::other;

pub const STRUCTURE_FOLDER: &str = "structure";

pub struct DimensionTables {
	directory: PathBuf,
	lighting: Lighting,
	shared: SharedTables,
	/// How many states and biomes the files on disk hold. `None` until this render has written them once, since a new pack
	/// changes the block table even when no state is new.
	written: Option<(usize, usize)>,
}

impl DimensionTables {
	pub fn open(dimension_dir: &Path) -> Result<Self> {
		let directory = dimension_dir.join(STRUCTURE_FOLDER);
		fs::create_dir_all(&directory)?;
		let folder = dimension_dir.file_name().and_then(|name| name.to_str()).unwrap_or_default();
		Ok(Self {
			shared: SharedTables::new(load_states(&directory)?, load_biomes(&directory)?),
			lighting: lighting(folder),
			directory,
			written: None,
		})
	}

	pub fn shared(&self) -> &SharedTables {
		&self.shared
	}

	/// Writes the tables when they grew since the last write. Returns whether anything was written.
	pub fn flush(&mut self, pack: &Pack, atlas: &Atlas) -> Result<bool> {
		let sizes = self.shared.sizes();
		if self.written == Some(sizes) {
			return Ok(false);
		}
		let (states, blocks, biomes) = self.shared.read(|states, biomes| -> Result<_> {
			let json = states.to_json().map_err(other)?;
			let blocks = serde_json::to_vec(&pack.block_table(states.states(), atlas, &self.lighting))?;
			let biomes = serde_json::to_vec(&pack.biome_table(biomes.names()))?;
			Ok((json, blocks, biomes))
		})?;
		atomic::write(&self.directory.join("states.json"), states)?;
		atomic::write(&self.directory.join("blocks.json"), blocks)?;
		atomic::write(&self.directory.join("biomes.json"), biomes)?;
		self.written = Some(sizes);
		Ok(true)
	}
}

fn load_states(directory: &Path) -> Result<StateTable> {
	match fs::read(directory.join("states.json")) {
		Ok(json) => StateTable::from_json(&json).map_err(other),
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(StateTable::default()),
		Err(error) => Err(error.into()),
	}
}

#[derive(Deserialize)]
struct StoredBiome {
	name: String,
}

fn load_biomes(directory: &Path) -> Result<BiomeTable> {
	let mut biomes = BiomeTable::with_plains();
	match fs::read(directory.join("biomes.json")) {
		Ok(json) => {
			let stored: Vec<StoredBiome> = serde_json::from_slice(&json)?;
			biomes.extend(stored.into_iter().map(|biome| biome.name));
			Ok(biomes)
		}
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(biomes),
		Err(error) => Err(error.into()),
	}
}
