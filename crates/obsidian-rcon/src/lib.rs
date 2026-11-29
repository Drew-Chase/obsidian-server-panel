//! Minecraft's RCON protocol. A client talks to one server, and a link reconnects after any failure.

mod client;
mod link;
#[cfg(test)]
mod testing;

use obsidian_common::CommonError;
use thiserror::Error;

pub use client::RconClient;
pub use link::RconLink;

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
