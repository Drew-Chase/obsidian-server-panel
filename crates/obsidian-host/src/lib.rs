//! `obsidian-host`, the agent on a hosting VPS: one panel container per account, the Minecraft and
//! HTTPS edge in front of them, their DNS records and the wildcard certificate, and the billing
//! and panel APIs. `docs/hosting-architecture.md` records the design.

pub mod accounts;
pub mod api;
pub mod certs;
pub mod config;
pub mod disk;
pub mod dns;
pub mod host;
pub mod net;
pub mod ports;
pub mod registry;
pub mod runtime;
pub mod serve;
pub mod tiers;

#[cfg(test)]
pub(crate) mod testing;
