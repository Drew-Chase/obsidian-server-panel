//! The host agent's public edge: the Minecraft router on 25565, which picks a backend from the
//! handshake's host name, and the HTTPS reverse proxy for account panels. Both read one
//! [`RouteTable`] that the agent replaces whole while connections run.

mod accept;
mod https;
mod limit;
mod minecraft;
mod splice;
mod table;
mod tls;

pub use https::{ChallengeResponder, HttpRedirect, HttpsConfig, HttpsProxy};
pub use limit::Limits;
pub use minecraft::{MinecraftConfig, MinecraftRouter};
pub use table::{JavaBackend, RouteTable, RouteTableBuilder, Routes};
pub use tls::{CertResolver, TlsError, certified_key_from_pem, crypto_provider};
