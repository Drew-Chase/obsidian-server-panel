//! The layout of a dimension's structure folder, and how a cell's bundle is read back from it. Each region keeps its sections
//! in one pack.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::cell::{SectionStore, assemble};
use super::pack::PackReader;
use crate::error::Result;
use crate::region::CHUNKS_PER_SIDE;

const STRUCTURE: &str = "structure";
const PACK_FOLDER: &str = "regions";
const REGION_CHUNKS: i32 = CHUNKS_PER_SIDE as i32;

/// The region that holds a chunk, as region x and region z.
pub(super) fn region_of(chunk_x: i32, chunk_z: i32) -> (i32, i32) {
    (chunk_x.div_euclid(REGION_CHUNKS), chunk_z.div_euclid(REGION_CHUNKS))
}

/// Where a region's pack is kept, relative to its dimension folder.
pub fn region_pack_path((region_x, region_z): (i32, i32)) -> String {
    format!("{STRUCTURE}/{PACK_FOLDER}/r.{region_x}.{region_z}.obsr")
}

/// The bundle of one cell, read from the structure folder of its dimension.
pub fn cell_bundle(folder: &Path, cell: [i32; 3]) -> Result<Vec<u8>> {
    let mut store = RegionStore {
        folder: folder.to_path_buf(),
        packs: HashMap::new(),
    };
    assemble(cell, &mut store)
}

/// The sections of one bundle, each read from its region's pack. Each pack is opened once per bundle.
struct RegionStore {
    folder: PathBuf,
    packs: HashMap<(i32, i32), Option<PackReader>>,
}

impl SectionStore for RegionStore {
    fn section(&mut self, chunk_x: i32, section_y: i32, chunk_z: i32) -> Result<Option<Vec<u8>>> {
        let region = region_of(chunk_x, chunk_z);
        if !self.packs.contains_key(&region) {
            let pack = PackReader::open(&self.folder.join(region_pack_path(region)))?;
            self.packs.insert(region, pack);
        }
        match self.packs.get_mut(&region) {
            Some(Some(pack)) => pack.section([chunk_x, section_y, chunk_z]),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::cell::read_bundle;
    use super::super::pack::write_pack;
    use super::super::volume::{Light, Volume};
    use super::*;

    fn record() -> Vec<u8> {
        Volume {
            origin: [0, 0, 0],
            size: [16; 3],
            palette: vec![1],
            indices: vec![0; 4096],
            sky: Light::Uniform(15),
            block: Light::Uniform(0),
            biomes: None,
        }
        .encode()
    }

    #[test]
    fn a_bundle_holds_the_sections_of_its_pack_and_the_border() {
        let dir = tempfile::tempdir().unwrap();
        let pack_path = dir.path().join(STRUCTURE).join(PACK_FOLDER).join("r.0.0.obsr");
        write_pack(&pack_path, |pack| pack.push([0, 0, 0], &record())).unwrap();
        let (_, records) = read_bundle(&cell_bundle(dir.path(), [0, 0, 0]).unwrap()).unwrap();
        assert_eq!(records.len(), 1 + 26, "one own section and the 26 border volumes");
        let (_, empty) = read_bundle(&cell_bundle(dir.path(), [9, 0, 9]).unwrap()).unwrap();
        assert_eq!(empty.len(), 26, "a cell with no pack is only its border");
    }
}
