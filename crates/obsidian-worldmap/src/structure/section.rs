//! Converts a parsed section into the volume record stored for it.

use super::cell::OPEN_SKY;
use super::tables::{PLAINS_ID, SharedTables};
use super::volume::{BIOME_CELLS, Biomes, Light, Volume};
use crate::chunk::{BlockState, Light as ChunkLight, Section, is_invisible};

/// Converts a section into its volume, giving ids to the states and biomes the tables have not seen yet. Each overlay replaces
/// the voxel at its index with the state it names, which the section's own palette need not hold.
pub fn section_volume(section: &Section, origin: [i32; 3], tables: &SharedTables, overlays: &[(usize, BlockState)]) -> Volume {
    let mut palette: Vec<u32> = section.palette().iter().map(|state| tables.state_id(state)).collect();
    let mut indices = section.indices().to_vec();
    for (index, state) in overlays {
        let id = tables.state_id(state);
        let slot = match palette.iter().position(|&existing| existing == id) {
            Some(slot) => slot,
            None => {
                palette.push(id);
                palette.len() - 1
            }
        };
        indices[*index] = slot as u16;
    }
    Volume {
        origin,
        size: [16; 3],
        palette,
        indices,
        sky: light(section.sky_light()),
        block: light(section.block_light()),
        biomes: Some(biome_cells(section, tables)),
    }
}

/// An all-air section with open-sky light reads back as the air a missing section already gives, so it is not stored.
pub fn is_open_air(section: &Section, volume: &Volume) -> bool {
    section.palette().iter().all(|state| is_invisible(&state.name))
        && (0..volume.voxels()).all(|index| volume.sky.at(index) == OPEN_SKY && volume.block.at(index) == 0)
}

fn light(light: &ChunkLight) -> Light {
    match light {
        ChunkLight::Uniform(level) => Light::Uniform(*level),
        ChunkLight::Packed(bytes) => Light::Nibbles(bytes.to_vec()),
    }
}

fn biome_cells(section: &Section, tables: &SharedTables) -> Biomes {
    if section.biome_palette().is_empty() {
        return Biomes {
            palette: vec![PLAINS_ID],
            indices: vec![0; BIOME_CELLS],
        };
    }
    let palette = section.biome_palette().iter().map(|name| tables.biome_id(name)).collect();
    let indices = if section.biome_indices().is_empty() {
        vec![0; BIOME_CELLS]
    } else {
        section.biome_indices().to_vec()
    };
    Biomes { palette, indices }
}

#[cfg(test)]
mod tests {
    use super::super::tables::{BiomeTable, StateTable};
    use super::*;
    use crate::chunk::Chunk;
    use crate::test_support::chunk_nbt;

    #[test]
    fn overlays_replace_the_voxels_they_name() {
        let chunk = Chunk::parse(&chunk_nbt(0, 0, 3955, &[((2, 0, 2), "minecraft:stone")])).unwrap();
        let section = &chunk.sections()[0];
        let cushion = BlockState {
            name: "minecraft:cushion".into(),
            properties: Default::default(),
        };
        let tables = SharedTables::new(StateTable::default(), BiomeTable::with_plains());
        let volume = section_volume(section, [0, 0, 0], &tables, &[(17, cushion.clone())]);
        assert_eq!(volume.palette[usize::from(volume.indices[17])], tables.state_id(&cushion));
        let stone = section.palette().iter().find(|state| state.name == "minecraft:stone").unwrap();
        assert_eq!(volume.palette[usize::from(volume.indices[34])], tables.state_id(stone));
    }
}
