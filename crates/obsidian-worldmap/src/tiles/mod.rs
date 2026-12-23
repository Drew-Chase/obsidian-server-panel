pub mod detail;

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

use crate::biome::Biome;
use crate::chunk::{BlockState, Chunk};
use crate::colour::BlockColours;
use crate::error::Result;
use crate::world::BlockWorld;
use crate::region::CHUNKS_PER_SIDE;

const CHUNK_PIXELS: i32 = 16;
pub const REGION_PIXELS: u32 = CHUNKS_PER_SIDE as u32 * CHUNK_PIXELS as u32;
/// Brightness change per block of height difference against the northern neighbour, and the difference it stops at.
const SLOPE_STEP: f32 = 0.08;
const SLOPE_LIMIT: i32 = 3;

/// The height of a column that holds no block.
pub const MISSING_HEIGHT: i16 = i16::MIN;
const REGION_SIDE: usize = REGION_PIXELS as usize;

/// One region seen from above, filled a chunk at a time so a region never has to be held in memory whole. Each column keeps
/// the colour and height of its surface; the relief shading that needs a column's northern neighbour is applied at the end.
pub struct TileCanvas {
	origin: (i32, i32),
	roofed: bool,
	colours: Vec<[u8; 3]>,
	heights: Vec<i16>,
}

impl TileCanvas {
	/// `roofed` dimensions have a ceiling, so their surface is the highest floor under it.
	pub fn new(region_x: i32, region_z: i32, roofed: bool) -> Self {
		Self {
			origin: (region_x * CHUNKS_PER_SIDE as i32, region_z * CHUNKS_PER_SIDE as i32),
			roofed,
			colours: vec![[0; 3]; REGION_SIDE * REGION_SIDE],
			heights: vec![MISSING_HEIGHT; REGION_SIDE * REGION_SIDE],
		}
	}

	/// Draws the columns of a chunk of this region. Chunks of other regions are ignored.
	pub fn draw_chunk(&mut self, chunk: &Chunk, colours: &mut BlockColours) {
		let base_x = (chunk.x - self.origin.0) * CHUNK_PIXELS;
		let base_z = (chunk.z - self.origin.1) * CHUNK_PIXELS;
		let extent = 0..=REGION_PIXELS as i32 - CHUNK_PIXELS;
		if !(extent.contains(&base_x) && extent.contains(&base_z)) {
			return;
		}
		let biomes = colours.biomes();
		for local_z in 0..CHUNK_PIXELS as usize {
			for local_x in 0..CHUNK_PIXELS as usize {
				let Some((y, state)) = chunk.surface_where(local_x, local_z, self.roofed, |state| !colours.is_decoration(state)) else { continue };
				let biome = chunk.biome_at(local_x, y, local_z).map_or(&Biome::PLAINS, |id| biomes.get(id));
				let world_x = chunk.x * CHUNK_PIXELS + local_x as i32;
				let world_z = chunk.z * CHUNK_PIXELS + local_z as i32;
				let index = (base_z as usize + local_z) * REGION_SIDE + base_x as usize + local_x;
				self.colours[index] = colours.colour(state, biome, world_x, world_z);
				self.heights[index] = y.clamp(i32::from(i16::MIN) + 1, i32::from(i16::MAX)) as i16;
			}
		}
	}

	/// The height of each column's surface block, row by row from the north, [`MISSING_HEIGHT`] where there is none.
	pub fn heights(&self) -> &[i16] {
		&self.heights
	}

	/// The heights along the southern edge, which the region to the south shades its first row against.
	pub fn southern_edge(&self) -> &[i16] {
		&self.heights[REGION_SIDE * (REGION_SIDE - 1)..]
	}

	/// The finished image. `north` holds the southern edge of the region to the north, when it is known.
	pub fn image(&self, north: Option<&[i16]>) -> RgbaImage {
		let mut image = RgbaImage::new(REGION_PIXELS, REGION_PIXELS);
		for pz in 0..REGION_SIDE {
			for px in 0..REGION_SIDE {
				let index = pz * REGION_SIDE + px;
				let height = self.heights[index];
				if height == MISSING_HEIGHT {
					continue;
				}
				let northern = match pz {
					0 => north.and_then(|edge| edge.get(px).copied()),
					_ => Some(self.heights[index - REGION_SIDE]),
				};
				let northern = northern.filter(|&other| other != MISSING_HEIGHT).map(i32::from);
				let factor = shade_factor(i32::from(height)) * slope_factor(i32::from(height), northern);
				let [r, g, b] = shade(self.colours[index], factor);
				image.put_pixel(px as u32, pz as u32, Rgba([r, g, b, 255]));
			}
		}
		image
	}
}

/// Darkens lower blocks so terrain reads as relief.
pub(crate) fn shade_factor(world_y: i32) -> f32 {
	let height = ((world_y + 64) as f32 / 384.0).clamp(0.0, 1.0);
	0.55 + 0.45 * height
}

/// Brightens a column that rises above its northern neighbour and darkens one that sits below it, as the in-game map
/// does, so slopes and cliffs read from above. Columns with no known neighbour are left as they are.
pub(crate) fn slope_factor(y: i32, north: Option<i32>) -> f32 {
	north.map_or(1.0, |north| 1.0 + (y - north).clamp(-SLOPE_LIMIT, SLOPE_LIMIT) as f32 * SLOPE_STEP)
}

/// Height of the ground in the column at absolute block `x`, `z`, when its chunk is loaded.
pub(crate) fn top_height(world: &BlockWorld, colours: &mut BlockColours, x: i32, z: i32, roofed: bool) -> Option<i32> {
	surface_top(world, colours, x, z, roofed).map(|(y, _)| y)
}

/// The block in the column at absolute block `x`, `z` that a top-down view shows. Plants and other decorations are passed
/// over, so the ground beneath them shows.
pub(crate) fn surface_top<'w>(world: &'w BlockWorld, colours: &mut BlockColours, x: i32, z: i32, roofed: bool) -> Option<(i32, &'w BlockState)> {
	let chunk = world.chunk(x.div_euclid(CHUNK_PIXELS), z.div_euclid(CHUNK_PIXELS))?;
	chunk.surface_where(x.rem_euclid(CHUNK_PIXELS) as usize, z.rem_euclid(CHUNK_PIXELS) as usize, roofed, |state| {
		!colours.is_decoration(state)
	})
}

fn shade(colour: [u8; 3], factor: f32) -> [u8; 3] {
	colour.map(|channel| (f32::from(channel) * factor).min(255.0) as u8)
}

pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>> {
	let mut png = Vec::new();
	image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
	Ok(png)
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::assets::AssetStore;
	use crate::biome::BiomeRegistry;
	use crate::chunk::BlockDefaults;
	use crate::colour::fallback;
	use crate::test_support::chunk_nbt;

	fn render_tile(blocks: &[((usize, usize, usize), &str)], colours: &mut BlockColours) -> RgbaImage {
		let mut chunk = Chunk::parse(&chunk_nbt(0, 0, 3955, blocks)).unwrap();
		chunk.fill_default_properties(&BlockDefaults::default());
		let mut canvas = TileCanvas::new(0, 0, false);
		canvas.draw_chunk(&chunk, colours);
		canvas.image(None)
	}

	#[test]
	fn draws_the_top_block_with_height_shading() {
		let assets = AssetStore::default();
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		let image = render_tile(&[((0, 0, 0), "minecraft:stone"), ((0, 1, 0), "minecraft:grass_block")], &mut colours);
		let [r, g, b] = shade(fallback("minecraft:grass_block"), shade_factor(1));
		assert_eq!(image.get_pixel(0, 0), &Rgba([r, g, b, 255]));
		assert_eq!(image.get_pixel(1, 0)[3], 0);
	}

	#[test]
	fn shows_the_ground_beneath_a_plant_instead_of_the_plant() {
		let mut assets = AssetStore::default();
		assets.insert("minecraft".into(), "blockstates/poppy.json".into(), br#"{"variants": {"": {"model": "minecraft:block/cross"}}}"#.to_vec());
		assets.insert(
			"minecraft".into(),
			"models/block/cross.json".into(),
			br##"{"textures": {"cross": "minecraft:block/poppy"}, "elements": [{"from": [0,0,8], "to": [16,16,8], "faces": {"north": {"texture": "#cross"}}}]}"##.to_vec(),
		);
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		let image = render_tile(&[((0, 0, 0), "minecraft:stone"), ((0, 1, 0), "minecraft:poppy")], &mut colours);
		let [r, g, b] = shade(fallback("minecraft:stone"), shade_factor(0));
		assert_eq!(image.get_pixel(0, 0), &Rgba([r, g, b, 255]));
	}

	#[test]
	fn columns_above_their_northern_neighbour_are_brighter_and_those_below_darker() {
		let assets = AssetStore::default();
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		let blocks = [((0, 0, 0), "minecraft:stone"), ((0, 2, 1), "minecraft:stone"), ((0, 0, 2), "minecraft:stone")];
		let image = render_tile(&blocks, &mut colours);
		let flat = shade(fallback("minecraft:stone"), shade_factor(0))[0];
		assert_eq!(image.get_pixel(0, 0)[0], flat, "no neighbour to the north");
		assert!(image.get_pixel(0, 1)[0] > shade(fallback("minecraft:stone"), shade_factor(2))[0], "rises above the north");
		assert!(image.get_pixel(0, 2)[0] < flat, "sits below the north");
	}

	#[test]
	fn the_first_row_is_shaded_against_the_region_to_the_north() {
		let assets = AssetStore::default();
		let biomes = BiomeRegistry::default();
		let mut colours = BlockColours::new(&assets, &biomes);
		let mut chunk = Chunk::parse(&chunk_nbt(0, 0, 3955, &[((0, 2, 0), "minecraft:stone")])).unwrap();
		chunk.fill_default_properties(&BlockDefaults::default());
		let mut canvas = TileCanvas::new(0, 0, false);
		canvas.draw_chunk(&chunk, &mut colours);
		let mut north = vec![MISSING_HEIGHT; REGION_SIDE];
		let unknown = canvas.image(Some(&north)).get_pixel(0, 0)[0];
		north[0] = 0;
		assert!(canvas.image(Some(&north)).get_pixel(0, 0)[0] > unknown, "rises above the region to the north");
		assert_eq!(canvas.heights()[0], 2);
		assert_eq!(canvas.southern_edge().len(), REGION_SIDE);
	}

	#[test]
	fn encodes_a_png_that_decodes_back_to_the_region_size() {
		let png = encode_png(&RgbaImage::new(REGION_PIXELS, REGION_PIXELS)).unwrap();
		let decoded = image::load_from_memory(&png).unwrap();
		assert_eq!((decoded.width(), decoded.height()), (REGION_PIXELS, REGION_PIXELS));
	}
}
