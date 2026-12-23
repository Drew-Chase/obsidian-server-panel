//! The assets, biomes and block defaults that a set of renders shares, and the renderer that draws regions with them.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use image::RgbaImage;

use crate::assets::AssetStore;
use crate::atlas::{Atlas, block_textures};
use crate::biome::BiomeRegistry;
use crate::chunk::{BlockDefaults, BlockState};
use crate::models::Blockstate;
use crate::structure::{self, BiomeEntry, BlockTable, Lighting, SharedTables};
use crate::colour::{BlockColours, SurfaceCache};
use crate::error::Result;
use crate::region::RegionFile;
use crate::render::RegionRender;
use crate::render::pass;
use crate::tiles::detail;

/// Where a pack's data comes from. Mods load after the client and server jars, so they override both, as in the game.
pub struct PackSources<'a> {
	pub client_jar: &'a Path,
	pub server_jar: &'a Path,
	pub mod_jars: &'a [PathBuf],
	pub blocks_report: &'a Path,
}

/// Loaded once per build: the assets, biome definitions and block defaults every region is drawn with.
pub struct Pack {
	assets: AssetStore,
	biomes: BiomeRegistry,
	defaults: BlockDefaults,
}

impl Pack {
	pub fn load(sources: &PackSources<'_>) -> Result<Self> {
		let mut assets = AssetStore::default();
		assets.add_jar(sources.client_jar)?;
		let mut biomes = BiomeRegistry::default();
		biomes.add_jar(sources.server_jar)?;
		for jar in sources.mod_jars {
			assets.add_jar(jar)?;
			biomes.add_jar(jar)?;
		}
		let mut defaults = BlockDefaults::parse(&std::fs::read(sources.blocks_report)?)?;
		infer_mod_defaults(&assets, &mut defaults);
		Ok(Self { assets, biomes, defaults })
	}

	/// One textured detail tile of a region. `cache` keeps the textures decoded so far, so tiles drawn in a row reuse them.
	pub fn render_detail_tile(&self, cache: &mut SurfaceCache, region: &RegionFile, tile: (usize, usize), roofed: bool) -> Result<RgbaImage> {
		let mut colours = BlockColours::with_cache(&self.assets, &self.biomes, std::mem::take(cache));
		let image = detail::render_detail_tile(region, tile.0, tile.1, roofed, &self.defaults, &mut colours);
		*cache = colours.into_cache();
		image
	}

	pub fn block_table(&self, states: &[BlockState], atlas: &Atlas, lighting: &Lighting) -> BlockTable {
		structure::block_table(&self.assets, states, atlas, lighting)
	}

	pub fn biome_table(&self, names: &[String]) -> Vec<BiomeEntry> {
		structure::biome_table(&self.assets, &self.biomes, names)
	}
}

/// Mod blocks are missing from the vanilla report, so their defaults are inferred from their blockstates.
fn infer_mod_defaults(assets: &AssetStore, defaults: &mut BlockDefaults) {
	for (name, json) in assets.blockstates() {
		if defaults.knows(&name) {
			continue;
		}
		if let Some(properties) = Blockstate::parse(json).ok().and_then(|blockstate| blockstate.default_properties()) {
			defaults.insert_inferred(name, properties);
		}
	}
}

/// Draws the regions of one pack, on as many threads as call it. The atlas is fixed by the pack, so every region's UVs agree
/// with each other.
pub struct Renderer<'a> {
	pack: &'a Pack,
	/// Decoded surfaces, one set per region being drawn at a time, handed from one region to the next.
	surfaces: Mutex<Vec<SurfaceCache>>,
	atlas: Atlas,
}

impl<'a> Renderer<'a> {
	pub fn new(pack: &'a Pack) -> Self {
		Self {
			pack,
			surfaces: Mutex::new(Vec::new()),
			atlas: {
				let textures = block_textures(&pack.assets);
				Atlas::build(&pack.assets, textures.ids.iter().map(String::as_str), &textures.translucent, &textures.large)
			},
		}
	}

	pub fn atlas(&self) -> &Atlas {
		&self.atlas
	}

	/// Reads and draws one region without publishing it. `roofed` dimensions are drawn from under their ceiling.
	pub fn render_region(&self, region: &Path, dimension_dir: &Path, roofed: bool, tables: &SharedTables) -> Result<RegionRender> {
		let cache = self.surfaces.lock().unwrap_or_else(PoisonError::into_inner).pop().unwrap_or_default();
		let mut colours = BlockColours::with_cache(&self.pack.assets, &self.pack.biomes, cache);
		let rendered = pass::render(region, dimension_dir, roofed, &self.pack.defaults, tables, &mut colours);
		self.surfaces.lock().unwrap_or_else(PoisonError::into_inner).push(colours.into_cache());
		rendered
	}
}

#[cfg(test)]
mod tests {
	use std::collections::BTreeMap;

	use super::*;
	use crate::test_support::write_jar;

	#[test]
	fn mod_blocks_the_report_lacks_get_defaults_from_their_blockstates() {
		let dir = tempfile::tempdir().unwrap();
		let jar = dir.path().join("mod.jar");
		write_jar(
			&jar,
			&[(
				"assets/techreborn/blockstates/alloy_smelter.json",
				br#"{"variants": {"active=false,facing=north": {"model": "techreborn:block/a"}, "active=true,facing=north": {"model": "techreborn:block/b"}}}"#,
			)],
		);
		let mut assets = AssetStore::default();
		assets.add_jar(&jar).unwrap();
		let mut defaults = BlockDefaults::parse(b"{}").unwrap();
		infer_mod_defaults(&assets, &mut defaults);
		let mut bare = BlockState {
			name: "techreborn:alloy_smelter".into(),
			properties: BTreeMap::new(),
		};
		defaults.fill(&mut bare);
		assert_eq!(bare.properties.get("active").map(String::as_str), Some("false"));
	}
}
