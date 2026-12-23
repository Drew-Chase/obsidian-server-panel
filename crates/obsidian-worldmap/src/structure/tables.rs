//! The block states and biomes of one dimension, by id. Ids are assigned in the order states are first seen and never change,
//! so stored volumes stay valid as the tables grow. Id 0 is air in the state table and plains in the biome table.

use std::collections::{BTreeMap, HashMap};
use std::sync::{PoisonError, RwLock};

use serde::{Deserialize, Serialize};

use crate::chunk::BlockState;
use crate::error::{Result, WorldmapError};

pub const AIR_ID: u32 = 0;
pub const PLAINS_ID: u16 = 0;

#[derive(Serialize, Deserialize)]
struct StoredState {
    name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    properties: BTreeMap<String, String>,
}

pub struct StateTable {
    states: Vec<BlockState>,
    ids: HashMap<BlockState, u32>,
}

impl Default for StateTable {
    fn default() -> Self {
        let mut table = Self {
            states: Vec::new(),
            ids: HashMap::new(),
        };
        table.extend([BlockState {
            name: "minecraft:air".into(),
            properties: BTreeMap::new(),
        }]);
        table
    }
}

impl StateTable {
    pub fn id(&self, state: &BlockState) -> Option<u32> {
        self.ids.get(state).copied()
    }

    pub fn states(&self) -> &[BlockState] {
        &self.states
    }

    /// Appends the states not held yet, in the order given.
    pub fn extend(&mut self, states: impl IntoIterator<Item = BlockState>) {
        for state in states {
            if !self.ids.contains_key(&state) {
                self.ids.insert(state.clone(), self.states.len() as u32);
                self.states.push(state);
            }
        }
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        let stored: Vec<StoredState> = self
            .states
            .iter()
            .map(|state| StoredState {
                name: state.name.clone(),
                properties: state.properties.clone(),
            })
            .collect();
        Ok(serde_json::to_vec(&stored)?)
    }

    pub fn from_json(json: &[u8]) -> Result<Self> {
        let stored: Vec<StoredState> = serde_json::from_slice(json)?;
        let mut table = Self::default();
        table.extend(stored.into_iter().map(|state| BlockState {
            name: state.name,
            properties: state.properties,
        }));
        if table.states.first().map(|state| state.name.as_str()) != Some("minecraft:air") {
            return Err(WorldmapError::Structure("the state table does not start with air".into()));
        }
        Ok(table)
    }
}

#[derive(Default)]
pub struct BiomeTable {
    names: Vec<String>,
    ids: HashMap<String, u16>,
}

impl BiomeTable {
    pub fn with_plains() -> Self {
        let mut table = Self::default();
        table.extend(["minecraft:plains".to_owned()]);
        table
    }

    pub fn id(&self, name: &str) -> Option<u16> {
        self.ids.get(name).copied()
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn extend(&mut self, names: impl IntoIterator<Item = String>) {
        for name in names {
            if !self.ids.contains_key(&name) {
                self.ids.insert(name.clone(), self.names.len() as u16);
                self.names.push(name);
            }
        }
    }
}

/// A dimension's tables while regions are read on several threads. An id is handed out the first time a state or biome is seen,
/// so a region needs no pass of its own to collect what it uses.
pub struct SharedTables {
    states: RwLock<StateTable>,
    biomes: RwLock<BiomeTable>,
}

impl SharedTables {
    pub fn new(states: StateTable, biomes: BiomeTable) -> Self {
        Self {
            states: RwLock::new(states),
            biomes: RwLock::new(biomes),
        }
    }

    pub fn state_id(&self, state: &BlockState) -> u32 {
        if let Some(id) = self.states.read().unwrap_or_else(PoisonError::into_inner).id(state) {
            return id;
        }
        let mut states = self.states.write().unwrap_or_else(PoisonError::into_inner);
        states.extend([state.clone()]);
        states.id(state).unwrap_or(AIR_ID)
    }

    pub fn biome_id(&self, name: &str) -> u16 {
        if let Some(id) = self.biomes.read().unwrap_or_else(PoisonError::into_inner).id(name) {
            return id;
        }
        let mut biomes = self.biomes.write().unwrap_or_else(PoisonError::into_inner);
        biomes.extend([name.to_owned()]);
        biomes.id(name).unwrap_or(PLAINS_ID)
    }

    /// How many states and biomes the tables hold, which only ever grows.
    pub fn sizes(&self) -> (usize, usize) {
        (
            self.states.read().unwrap_or_else(PoisonError::into_inner).states().len(),
            self.biomes.read().unwrap_or_else(PoisonError::into_inner).names().len(),
        )
    }

    /// Reads both tables at once, for writing them out.
    pub fn read<T>(&self, read: impl FnOnce(&StateTable, &BiomeTable) -> T) -> T {
        let states = self.states.read().unwrap_or_else(PoisonError::into_inner);
        let biomes = self.biomes.read().unwrap_or_else(PoisonError::into_inner);
        read(&states, &biomes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stone() -> BlockState {
        BlockState {
            name: "minecraft:stone".into(),
            properties: BTreeMap::new(),
        }
    }

    #[test]
    fn keeps_air_first_and_assigns_ids_in_order() {
        let mut table = StateTable::default();
        table.extend([stone(), stone()]);
        assert_eq!(table.id(&BlockState { name: "minecraft:air".into(), properties: BTreeMap::new() }), Some(AIR_ID));
        assert_eq!(table.id(&stone()), Some(1));
    }

    #[test]
    fn survives_a_json_round_trip_with_ids_unchanged() {
        let mut table = StateTable::default();
        table.extend([stone()]);
        let restored = StateTable::from_json(&table.to_json().unwrap()).unwrap();
        assert_eq!(restored.states(), table.states());
    }

    #[test]
    fn shared_tables_hand_out_an_id_on_first_sight_and_keep_it() {
        let tables = SharedTables::new(StateTable::default(), BiomeTable::with_plains());
        assert_eq!(tables.state_id(&stone()), 1);
        assert_eq!(tables.state_id(&stone()), 1);
        assert_eq!(tables.biome_id("minecraft:swamp"), 1);
        assert_eq!(tables.biome_id("minecraft:plains"), PLAINS_ID);
        assert_eq!(tables.sizes(), (2, 2));
    }

    #[test]
    fn keeps_plains_as_the_first_biome() {
        let mut biomes = BiomeTable::with_plains();
        biomes.extend(["minecraft:swamp".to_owned(), "minecraft:plains".to_owned()]);
        assert_eq!(biomes.id("minecraft:plains"), Some(PLAINS_ID));
        assert_eq!(biomes.id("minecraft:swamp"), Some(1));
    }
}
