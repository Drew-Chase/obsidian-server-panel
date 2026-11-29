//! Minecraft's RCON protocol. A client talks to one server, and a link reconnects after any failure.

mod client;
mod link;
mod properties;
#[cfg(test)]
mod testing;

use obsidian_common::CommonError;
use thiserror::Error;

pub use client::RconClient;
pub use link::RconLink;
pub use properties::{REDACTED, is_properties_file, rcon_address, redact_properties_text};

#[derive(Debug, Error)]
pub enum RconError {
	#[error("the server did not answer in time")]
	NoResponse,
	#[error("the password was rejected")]
	AuthFailed,
	#[error("{0}")]
	Protocol(&'static str),
	#[error(transparent)]
	Io(#[from] std::io::Error),
}

impl From<RconError> for CommonError {
	fn from(error: RconError) -> Self {
		Self::Other(format!("RCON: {error}"))
	}
}

pub type Result<T> = std::result::Result<T, RconError>;

/// The range each server's RCON port is drawn from. UPnP refuses these ports, and game ports never take them.
pub const RCON_PORTS: std::ops::RangeInclusive<u16> = 25600..=25699;
