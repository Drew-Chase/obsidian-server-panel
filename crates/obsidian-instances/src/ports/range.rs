use std::fmt;
use std::str::FromStr;

use obsidian_common::{CommonError, Result};
use obsidian_rcon::RCON_PORTS;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// An inclusive block of ports one user's servers are confined to. RCON ports inside it are skipped, never handed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct PortRange {
	pub start: u16,
	pub end: u16,
}

impl PortRange {
	pub fn new(start: u16, end: u16) -> Result<Self> {
		let range = Self { start, end };
		range.validate()?;
		Ok(range)
	}

	pub fn validate(self) -> Result<()> {
		if self.start == 0 || self.start > self.end {
			return Err(CommonError::Invalid(format!("{self} is not a port range; use a start between 1 and 65535 that is not above the end")));
		}
		if self.ports().next().is_none() {
			return Err(CommonError::Invalid(format!(
				"{self} only holds the RCON ports {} to {}",
				RCON_PORTS.start(),
				RCON_PORTS.end()
			)));
		}
		Ok(())
	}

	pub fn contains(self, port: u16) -> bool {
		(self.start..=self.end).contains(&port)
	}

	pub fn overlaps(self, other: Self) -> bool {
		self.start <= other.end && other.start <= self.end
	}

	/// The ports servers may use, in order.
	pub fn ports(self) -> impl Iterator<Item = u16> {
		(self.start..=self.end).filter(|port| !RCON_PORTS.contains(port))
	}

	pub fn usable(self) -> usize {
		self.ports().count()
	}
}

impl fmt::Display for PortRange {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}-{}", self.start, self.end)
	}
}

impl FromStr for PortRange {
	type Err = CommonError;

	fn from_str(text: &str) -> Result<Self> {
		let invalid = || CommonError::Invalid(format!("'{text}' is not a port range like 30000-30019"));
		let (start, end) = text.split_once('-').unwrap_or((text, text));
		let start = start.trim().parse().map_err(|_| invalid())?;
		let end = end.trim().parse().map_err(|_| invalid())?;
		Self::new(start, end)
	}
}

/// Reads `username=start-end` pairs separated by commas, as `OBSIDIAN_PORT_RANGES` provides them.
pub fn parse_assignments(text: &str) -> Result<Vec<(String, PortRange)>> {
	text.split(',')
		.map(str::trim)
		.filter(|entry| !entry.is_empty())
		.map(|entry| {
			let (username, range) = entry
				.split_once('=')
				.ok_or_else(|| CommonError::Invalid(format!("'{entry}' is not an assignment like alice=30000-30019")))?;
			let username = username.trim();
			if username.is_empty() {
				return Err(CommonError::Invalid(format!("'{entry}' names no user")));
			}
			Ok((username.to_owned(), range.parse()?))
		})
		.collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn parses_ranges_and_single_ports() {
		assert_eq!("30000-30019".parse::<PortRange>().expect("range"), PortRange { start: 30000, end: 30019 });
		assert_eq!(" 25565 ".parse::<PortRange>().expect("single"), PortRange { start: 25565, end: 25565 });
		assert!("30019-30000".parse::<PortRange>().is_err());
		assert!("0-10".parse::<PortRange>().is_err());
		assert!("70000-70010".parse::<PortRange>().is_err());
		assert!("a-b".parse::<PortRange>().is_err());
	}

	#[test]
	fn skips_rcon_ports() {
		let range = PortRange::new(25598, 25701).expect("range");
		assert_eq!(range.ports().collect::<Vec<_>>(), vec![25598, 25599, 25700, 25701]);
		assert!(PortRange::new(*RCON_PORTS.start(), *RCON_PORTS.end()).is_err());
	}

	#[test]
	fn detects_overlaps() {
		let first = PortRange::new(30000, 30019).expect("first");
		assert!(first.overlaps(PortRange::new(30019, 30030).expect("touching")));
		assert!(!first.overlaps(PortRange::new(30020, 30039).expect("next")));
	}

	#[test]
	fn parses_assignments() {
		let parsed = parse_assignments("alice=30000-30019, bob = 30020-30039,").expect("assignments");
		assert_eq!(parsed.len(), 2);
		assert_eq!(parsed[1], ("bob".to_owned(), PortRange { start: 30020, end: 30039 }));
		assert!(parse_assignments("alice").is_err());
		assert!(parse_assignments("=30000-30001").is_err());
	}
}
