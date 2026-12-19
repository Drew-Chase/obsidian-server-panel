//! The host agent's public edge. The Minecraft router on 25565 picks a backend from the
//! handshake's host name, reading a [`RouteTable`] that the agent replaces whole while
//! connections run.

mod accept;
mod limit;
mod minecraft;
mod splice;
mod table;

pub use limit::Limits;
pub use minecraft::{MinecraftConfig, MinecraftRouter};
pub use table::{JavaBackend, RouteTable, RouteTableBuilder, Routes};
