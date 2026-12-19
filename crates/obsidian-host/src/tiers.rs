use std::collections::HashSet;
use std::path::Path;

use obsidian_hosting_api::{LimitsError, Tier};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum TierError {
	#[error("could not read {path}: {source}")]
	Read { path: String, source: std::io::Error },
	#[error("tiers.toml is not valid: {0}")]
	Parse(#[from] toml::de::Error),
	#[error("tiers.toml defines no tier")]
	Empty,
	#[error("tier \"{0}\" is defined twice")]
	Duplicate(String),
	#[error("tier ids may only contain a-z, 0-9, '-' and '_', not \"{0}\"")]
	InvalidId(String),
	#[error("tier \"{id}\": {source}")]
	Limits { id: String, source: LimitsError },
}

#[derive(Deserialize)]
struct TierFile {
	#[serde(rename = "tier", default)]
	tiers: Vec<Tier>,
}

/// The plans from `tiers.toml`, in file order.
#[derive(Debug, Clone)]
pub struct Tiers(Vec<Tier>);

impl Tiers {
	pub fn load(path: &Path) -> Result<Self, TierError> {
		let text = std::fs::read_to_string(path).map_err(|source| TierError::Read { path: path.display().to_string(), source })?;
		Self::parse(&text)
	}

	pub fn parse(text: &str) -> Result<Self, TierError> {
		let file: TierFile = toml::from_str(text)?;
		Self::new(file.tiers)
	}

	pub fn new(tiers: Vec<Tier>) -> Result<Self, TierError> {
		if tiers.is_empty() {
			return Err(TierError::Empty);
		}
		let mut ids = HashSet::new();
		for tier in &tiers {
			let valid_id = !tier.id.is_empty() && tier.id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'));
			if !valid_id {
				return Err(TierError::InvalidId(tier.id.clone()));
			}
			if !ids.insert(tier.id.as_str()) {
				return Err(TierError::Duplicate(tier.id.clone()));
			}
			tier.limits.validate().map_err(|source| TierError::Limits { id: tier.id.clone(), source })?;
		}
		Ok(Self(tiers))
	}

	pub fn get(&self, id: &str) -> Option<&Tier> {
		self.0.iter().find(|tier| tier.id == id)
	}

	pub fn all(&self) -> &[Tier] {
		&self.0
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const SHIPPED: &str = include_str!("../tiers.toml");

	#[test]
	fn the_shipped_file_loads() {
		let tiers = Tiers::parse(SHIPPED).unwrap();
		let ports: Vec<u16> = tiers.all().iter().map(|tier| tier.limits.published_ports).collect();
		assert_eq!(ports, [2, 4, 8, 10]);
		let starter = tiers.get("starter").unwrap();
		assert!(starter.limits.memory_mb > 0);
		assert!(tiers.get("missing").is_none());
	}

	#[test]
	fn refuses_bad_files() {
		let tier = |id: &str, ports: u16, memory: u32| {
			format!("[[tier]]\nid = \"{id}\"\nname = \"T\"\nmemory_mb = {memory}\ncpu_millicores = 1000\ndisk_gb = 5\npublished_ports = {ports}\n")
		};
		assert!(matches!(Tiers::parse(""), Err(TierError::Empty)));
		assert!(matches!(Tiers::parse(&format!("{}{}", tier("a", 2, 1024), tier("a", 4, 1024))), Err(TierError::Duplicate(_))));
		assert!(matches!(Tiers::parse(&tier("Big Plan", 2, 1024)), Err(TierError::InvalidId(_))));
		assert!(matches!(Tiers::parse(&tier("a", 2, 0)), Err(TierError::Limits { .. })));
		assert!(matches!(Tiers::parse(&tier("a", 65, 1024)), Err(TierError::Limits { .. })));
		assert!(matches!(Tiers::parse("[[tier]]\nid = \"a\""), Err(TierError::Parse(_))));
	}
}
