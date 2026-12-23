//! One read of a region file that yields everything drawn from it: the structure pack, the top-down tile, the surface heights
//! and the named banners. Chunks are parsed one at a time, so a region is never held in memory whole.

use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;

use crate::atomic;
use crate::chunk::{Banner, BlockDefaults, read_chunk};
use crate::colour::BlockColours;
use crate::error::Result;
use crate::region::{CHUNKS_PER_SIDE, RegionFile};
use crate::structure::{Overlays, SharedTables, StagedPack, is_open_air, region_pack_path, section_volume, stage_pack};
use crate::tiles::{MISSING_HEIGHT, TileCanvas, encode_png};

const LAST_CHUNK: usize = CHUNKS_PER_SIDE - 1;
const CELL_CHUNKS: i32 = 4;
const CELL_SECTIONS: i32 = 4;
const CELLS_PER_SIDE: usize = CHUNKS_PER_SIDE / CELL_CHUNKS as usize;
/// The cell layer that bit 0 of a column's mask stands for, which puts the layers of every world height inside 64 bits.
const LOWEST_CELL: i32 = -32;

/// What one region wrote, stored as `regions/r.X.Z.json` in its dimension folder. Paths are relative to that folder.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegionManifest {
	pub x: i32,
	pub z: i32,
	pub tile: String,
	/// The surface height of every column as little-endian i16, row by row from the north: the top of the surface block,
	/// and -32768 where the column holds nothing.
	pub heights: String,
	/// Which 64-block cells hold structure: for each of the 8 by 8 columns of cells, row by row from the north, a
	/// little-endian u64 whose bit `b` stands for the cell layer `b - 32`. Base64.
	pub cells: String,
	pub banners: Vec<Banner>,
	/// Unix milliseconds when the region was drawn. Viewers key cached files by it, so a redraw replaces them.
	pub rendered_at: i64,
}

/// A region that has been read and drawn but not published: its pack waits beside the old one and its images are in memory.
pub struct RegionRender {
	region: (i32, i32),
	pack: StagedPack,
	tile: Vec<u8>,
	heights: Vec<u8>,
	cells: CellMask,
	banners: Vec<Banner>,
}

impl RegionRender {
	/// Puts the region's files in place and writes its manifest. The tables that name the pack's ids must be on disk first.
	pub fn publish(self, dimension_dir: &Path) -> Result<RegionManifest> {
		let (x, z) = self.region;
		let stem = format!("r.{x}.{z}");
		let tile = format!("tiles/{stem}.png");
		let heights = format!("heights/{stem}.bin");
		self.pack.commit()?;
		atomic::write(&dimension_dir.join(&tile), &self.tile)?;
		atomic::write(&dimension_dir.join(&heights), &self.heights)?;
		for stale in [dimension_dir.join("detail").join(&stem), dimension_dir.join("sections").join(&stem), dimension_dir.join("structure").join("sections").join(&stem)] {
			if stale.exists() {
				fs::remove_dir_all(&stale)?;
			}
		}
		let manifest = RegionManifest {
			x,
			z,
			tile,
			heights,
			cells: self.cells.encode(),
			banners: self.banners,
			rendered_at: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_millis() as i64),
		};
		let json = serde_json::to_vec(&manifest).map_err(std::io::Error::other)?;
		atomic::write(&dimension_dir.join("regions").join(format!("{stem}.json")), json)?;
		Ok(manifest)
	}
}

/// Reads the region at `path` once and draws it for the dimension folder `dimension_dir`. States and biomes the dimension's
/// tables have not seen get their ids here. `roofed` dimensions are drawn from under their ceiling.
pub(super) fn render(
	path: &Path,
	dimension_dir: &Path,
	roofed: bool,
	defaults: &BlockDefaults,
	tables: &SharedTables,
	colours: &mut BlockColours<'_>,
) -> Result<RegionRender> {
	let region = RegionFile::open(path)?;
	let (region_x, region_z) = region.region_coords();
	let overlays = Overlays::read(path);
	let mut canvas = TileCanvas::new(region_x, region_z, roofed);
	let mut cells = CellMask::default();
	let mut banners = Vec::new();
	let pack = stage_pack(&dimension_dir.join(region_pack_path((region_x, region_z))), |pack| {
		for local_z in 0..CHUNKS_PER_SIDE {
			for local_x in 0..CHUNKS_PER_SIDE {
				let Some(mut chunk) = read_chunk(&region, local_x, local_z) else { continue };
				chunk.fill_default_properties(defaults);
				for section in chunk.sections() {
					let key = [chunk.x, section.y(), chunk.z];
					let overlay = overlays.in_section(key);
					let volume = section_volume(section, [chunk.x * 16, section.y() * 16, chunk.z * 16], tables, overlay);
					if !overlay.is_empty() || !is_open_air(section, &volume) {
						pack.push(key, &volume.encode())?;
						cells.mark(local_x, local_z, section.y());
					}
				}
				canvas.draw_chunk(&chunk, colours);
				banners.extend(chunk.banners().iter().cloned());
			}
		}
		Ok(())
	})?;
	let north = northern_edge(path, region_x, region_z, roofed, defaults, colours);
	let tile = encode_png(&canvas.image(north.as_deref()))?;
	let heights = canvas
		.heights()
		.iter()
		.flat_map(|&height| if height == MISSING_HEIGHT { height } else { height.saturating_add(1) }.to_le_bytes())
		.collect();
	banners.sort_by_key(|banner| (banner.x, banner.z, banner.y));
	Ok(RegionRender {
		region: (region_x, region_z),
		pack,
		tile,
		heights,
		cells,
		banners,
	})
}

/// The surface heights along the southern edge of the region to the north, which the first row of a tile is shaded against.
/// A missing or unreadable neighbour gives `None`, which leaves that row unshaded.
fn northern_edge(path: &Path, region_x: i32, region_z: i32, roofed: bool, defaults: &BlockDefaults, colours: &mut BlockColours<'_>) -> Option<Vec<i16>> {
	let file = path.parent()?.join(format!("r.{region_x}.{}.mca", region_z - 1));
	let neighbour = RegionFile::open(&file).ok()?;
	let mut canvas = TileCanvas::new(region_x, region_z - 1, roofed);
	for local_x in 0..CHUNKS_PER_SIDE {
		if let Some(mut chunk) = read_chunk(&neighbour, local_x, LAST_CHUNK) {
			chunk.fill_default_properties(defaults);
			canvas.draw_chunk(&chunk, colours);
		}
	}
	Some(canvas.southern_edge().to_vec())
}

/// Which cells of a region hold structure, as one bit mask of layers for each column of cells.
#[derive(Clone, PartialEq, Eq, Debug)]
struct CellMask([u64; CELLS_PER_SIDE * CELLS_PER_SIDE]);

impl Default for CellMask {
	fn default() -> Self {
		Self([0; CELLS_PER_SIDE * CELLS_PER_SIDE])
	}
}

impl CellMask {
	fn mark(&mut self, local_chunk_x: usize, local_chunk_z: usize, section_y: i32) {
		let layer = section_y.div_euclid(CELL_SECTIONS) - LOWEST_CELL;
		if (0..64).contains(&layer) {
			let column = (local_chunk_z / CELL_CHUNKS as usize) * CELLS_PER_SIDE + local_chunk_x / CELL_CHUNKS as usize;
			self.0[column] |= 1 << layer;
		}
	}

	fn encode(&self) -> String {
		let bytes: Vec<u8> = self.0.iter().flat_map(|mask| mask.to_le_bytes()).collect();
		STANDARD.encode(bytes)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::biome::BiomeRegistry;
	use crate::structure::{BiomeTable, StateTable, cell_bundle, read_bundle};
	use crate::test_support::{chunk_nbt, chunk_nbt_with_sky_light, region_bytes, region_records, stone_assets, zlib};

	fn draw(region: &Path, out: &Path, tables: &SharedTables) -> RegionManifest {
		let assets = stone_assets();
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		render(region, out, false, &BlockDefaults::default(), tables, &mut colours).unwrap().publish(out).unwrap()
	}

	fn tables() -> SharedTables {
		SharedTables::new(StateTable::default(), BiomeTable::with_plains())
	}

	fn masks(manifest: &RegionManifest) -> Vec<u64> {
		let bytes = STANDARD.decode(&manifest.cells).unwrap();
		bytes.as_chunks::<8>().0.iter().map(|mask| u64::from_le_bytes(*mask)).collect()
	}

	#[test]
	fn one_read_writes_the_pack_the_tile_the_heights_and_the_cells() {
		let dir = tempfile::tempdir().unwrap();
		let region = dir.path().join("r.0.0.mca");
		let chunks = [(0, 0, chunk_nbt(0, 0, 3955, &[((1, 5, 2), "minecraft:stone")])), (9, 4, chunk_nbt(9, 4, 3955, &[((0, 0, 0), "minecraft:stone")]))];
		fs::write(&region, region_bytes(&chunks)).unwrap();
		let out = dir.path().join("out");
		let tables = tables();
		let manifest = draw(&region, &out, &tables);
		assert!(out.join(&manifest.tile).exists());
		let heights = fs::read(out.join(&manifest.heights)).unwrap();
		assert_eq!(heights.len(), 512 * 512 * 2);
		let height_at = |x: usize, z: usize| i16::from_le_bytes([heights[(z * 512 + x) * 2], heights[(z * 512 + x) * 2 + 1]]);
		assert_eq!(height_at(1, 2), 6, "the top of the block at y 5");
		assert_eq!(height_at(0, 0), MISSING_HEIGHT);
		let masks = masks(&manifest);
		assert_eq!(masks[0], 1 << 32, "chunk 0,0 lies in the first column of cells, layer 0");
		assert_eq!(masks[CELLS_PER_SIDE + 2], 1 << 32, "chunk 9,4 lies in column 2 of row 1");
		assert_eq!(masks.iter().filter(|mask| **mask != 0).count(), 2);
		let (_, records) = read_bundle(&cell_bundle(&out, [0, 0, 0]).unwrap()).unwrap();
		assert_eq!(records.len(), 1 + 26);
		assert_eq!(tables.sizes().0, 2, "air and stone");
	}

	#[test]
	fn only_all_air_sections_with_open_sky_light_are_left_out() {
		let dir = tempfile::tempdir().unwrap();
		let region = dir.path().join("r.0.0.mca");
		let chunks = [
			(0, 0, chunk_nbt(0, 0, 3955, &[((1, 1, 1), "minecraft:stone")])),
			(4, 0, chunk_nbt(4, 0, 3955, &[])),
			(8, 0, chunk_nbt_with_sky_light(8, 0, 3955, 0)),
			(12, 0, chunk_nbt(12, 0, 3955, &[((1, 1, 1), "minecraft:cave_air")])),
		];
		fs::write(&region, region_bytes(&chunks)).unwrap();
		let out = dir.path().join("out");
		let masks = masks(&draw(&region, &out, &tables()));
		assert_eq!(&masks[..4], [1 << 32, 0, 0, 0], "stored light of 0 under open sky is raised to open sky");
	}

	#[test]
	fn a_damaged_chunk_is_left_out_while_its_neighbours_are_drawn() {
		let dir = tempfile::tempdir().unwrap();
		let region = dir.path().join("r.0.0.mca");
		let good = chunk_nbt(0, 0, 3955, &[((1, 1, 1), "minecraft:stone")]);
		fs::write(&region, region_records(&[(0, 0, zlib(&good)), (1, 0, vec![0xde, 0xad, 0xbe, 0xef])])).unwrap();
		let out = dir.path().join("out");
		let manifest = draw(&region, &out, &tables());
		assert_eq!(masks(&manifest)[0], 1 << 32);
		assert!(out.join(&manifest.tile).exists());
	}

	#[test]
	fn nothing_replaces_the_old_pack_until_the_region_is_published() {
		let dir = tempfile::tempdir().unwrap();
		let region = dir.path().join("r.0.0.mca");
		fs::write(&region, region_bytes(&[(0, 0, chunk_nbt(0, 0, 3955, &[((1, 1, 1), "minecraft:stone")]))])).unwrap();
		let out = dir.path().join("out");
		let assets = stone_assets();
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		let tables = tables();
		let staged = render(&region, &out, false, &BlockDefaults::default(), &tables, &mut colours).unwrap();
		let pack = out.join("structure/regions/r.0.0.obsr");
		assert!(!pack.exists());
		drop(staged);
		assert!(!pack.with_extension("obsr.tmp").exists(), "an unpublished pack is removed");
	}
}
