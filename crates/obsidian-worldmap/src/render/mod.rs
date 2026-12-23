//! Draws regions: each is read once into its structure pack, top-down tile, surface heights and banner list, and published
//! together with a manifest of what was written. The browser meshes the structure.

mod pack;
mod pass;

pub use pack::{Pack, PackSources, Renderer};
pub use pass::{RegionManifest, RegionRender};
