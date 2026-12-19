//! World management for a server: list, import, reset, create, switch and delete worlds, each with an optional backup first.

mod apply;
mod archive;
mod level;
mod manager;
mod model;
mod name;
mod scan;

#[cfg(test)]
mod tests;

pub use manager::{PendingChange, WorldChange, WorldManager};
pub use model::{
	CreateWorldRequest, ImportWorldRequest, LevelSummary, ResetWorldRequest, WorldBackupOption, WorldInfo, WorldList,
	WorldOutcome, WorldTaskStarted,
};
pub use name::{normalize_seed, validate_name};
pub use scan::all_world_folders;
