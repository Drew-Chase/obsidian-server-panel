//! Sky and block light, stored per section as nibble arrays. A section whose cells all hold one level keeps only that level.

use fastnbt::ByteArray;

const PACKED_LEN: usize = 2048;
const LAYER: usize = 256;
/// The level open sky gives every cell that nothing covers.
pub const OPEN_SKY: u8 = 15;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Light {
	Uniform(u8),
	Packed(Box<[u8; PACKED_LEN]>),
}

impl Light {
	/// Nibbles in index order `y << 8 | z << 4 | x`, low nibble first. `None` when the array is not a section's size.
	fn from_nibbles(bytes: ByteArray) -> Option<Self> {
		let raw: Vec<u8> = bytes.into_inner().into_iter().map(|byte| byte as u8).collect();
		let packed: Box<[u8; PACKED_LEN]> = raw.into_boxed_slice().try_into().ok()?;
		let first = packed[0];
		if packed.iter().all(|&byte| byte == first) && first >> 4 == first & 0x0F {
			return Some(Self::Uniform(first & 0x0F));
		}
		Some(Self::Packed(packed))
	}

	/// The levels of every cell in the index order `at` reads, which collapse to one level when they all share it.
	pub fn from_levels(levels: &[u8]) -> Self {
		let first = levels[0];
		if levels.iter().all(|&level| level == first) {
			return Self::Uniform(first);
		}
		let mut packed = Box::new([0_u8; PACKED_LEN]);
		for (byte, pair) in packed.iter_mut().zip(levels.as_chunks::<2>().0) {
			*byte = pair[0] | (pair[1] << 4);
		}
		Self::Packed(packed)
	}

	pub fn at(&self, x: usize, y: usize, z: usize) -> u8 {
		match self {
			Self::Uniform(level) => *level,
			Self::Packed(bytes) => {
				let index = (y << 8) | (z << 4) | x;
				let byte = bytes[index / 2];
				if index.is_multiple_of(2) { byte & 0x0F } else { byte >> 4 }
			}
		}
	}
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionLight {
	pub sky: Light,
	pub block: Light,
}

impl SectionLight {
	/// The light of a section, and whether it stored sky light. A missing sky array reads as open sky until `inherit_sky`
	/// settles it, and a missing block array as no block light.
	pub fn new(sky: Option<ByteArray>, block: Option<ByteArray>) -> (Self, bool) {
		let sky = sky.and_then(Light::from_nibbles);
		let stored = sky.is_some();
		let light = Self {
			sky: sky.unwrap_or(Light::Uniform(OPEN_SKY)),
			block: block.and_then(Light::from_nibbles).unwrap_or(Light::Uniform(0)),
		};
		(light, stored)
	}
}

/// Gives each section without sky light of its own the light the game reads for it: the bottom layer of the nearest section
/// above that stored some, repeated down the section. Sections with nothing stored above them stay at open sky, which also
/// covers chunks and dimensions that store no sky light at all. `sections` runs from the highest section down.
pub fn inherit_sky<'a>(sections: impl Iterator<Item = (&'a mut Light, bool)>) {
	let mut above: Option<Vec<u8>> = None;
	for (sky, stored) in sections {
		if stored {
			above = Some((0..LAYER).map(|index| sky.at(index & 15, 0, index >> 4)).collect());
		} else if let Some(layer) = &above {
			let levels: Vec<u8> = (0..LAYER * 16).map(|index| layer[index % LAYER]).collect();
			*sky = Light::from_levels(&levels);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_single_level_collapses_to_one_value() {
		let light = Light::from_nibbles(ByteArray::new(vec![-1; PACKED_LEN])).unwrap();
		assert_eq!(light, Light::Uniform(15));
		assert_eq!(light.at(3, 7, 2), 15);
	}

	#[test]
	fn packed_cells_read_the_low_nibble_first() {
		let mut bytes = vec![-1_i8; PACKED_LEN];
		bytes[0] = 0x3A_u8 as i8;
		let light = Light::from_nibbles(ByteArray::new(bytes)).unwrap();
		assert_eq!((light.at(0, 0, 0), light.at(1, 0, 0)), (10, 3));
	}

	#[test]
	fn levels_round_trip_through_the_packed_form() {
		let levels: Vec<u8> = (0..4096).map(|index| (index % 16) as u8).collect();
		let light = Light::from_levels(&levels);
		assert_eq!(light.at(5, 3, 9), levels[(3 << 8) | (9 << 4) | 5]);
		assert_eq!(Light::from_levels(&[7; 4096]), Light::Uniform(7));
	}

	#[test]
	fn a_section_without_sky_light_takes_the_bottom_layer_of_the_one_above() {
		let mut levels = vec![15_u8; 4096];
		levels[(4 << 4) | 3] = 6;
		let mut top = Light::Uniform(OPEN_SKY);
		let mut lit = Light::from_levels(&levels);
		let mut below = Light::Uniform(OPEN_SKY);
		let mut deepest = Light::Uniform(OPEN_SKY);
		inherit_sky([(&mut top, false), (&mut lit, true), (&mut below, false), (&mut deepest, false)].into_iter());
		assert_eq!(top, Light::Uniform(OPEN_SKY), "nothing stored above it");
		assert_eq!((below.at(3, 0, 4), below.at(3, 15, 4), below.at(0, 9, 0)), (6, 6, 15));
		assert_eq!(deepest, below);
	}

	#[test]
	fn sections_under_dark_ground_inherit_darkness() {
		let mut ground = Light::Uniform(0);
		let mut cave = Light::Uniform(OPEN_SKY);
		inherit_sky([(&mut ground, true), (&mut cave, false)].into_iter());
		assert_eq!(cave, Light::Uniform(0));
	}

	#[test]
	fn rejects_arrays_of_the_wrong_size() {
		assert!(Light::from_nibbles(ByteArray::new(vec![0; 10])).is_none());
	}
}
