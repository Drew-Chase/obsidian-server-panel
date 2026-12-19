use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// An inclusive range of host ports the agent publishes for accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PortPool {
	pub start: u16,
	pub end: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("\"{0}\" is not a port range, expected 30000-30999")]
pub struct PortPoolError(String);

impl PortPool {
	pub fn is_empty(&self) -> bool {
		self.start == 0 || self.start > self.end
	}

	pub fn contains(&self, port: u16) -> bool {
		(self.start..=self.end).contains(&port)
	}

	pub fn len(&self) -> usize {
		if self.is_empty() { 0 } else { usize::from(self.end - self.start) + 1 }
	}

	/// The lowest `count` ports of the pool that are not in `taken`, or `None` when too few are free.
	pub fn pick(&self, taken: &BTreeSet<u16>, count: usize) -> Option<Vec<u16>> {
		if count == 0 {
			return Some(Vec::new());
		}
		let picked: Vec<u16> = (self.start..=self.end).filter(|port| !taken.contains(port)).take(count).collect();
		(picked.len() == count).then_some(picked)
	}
}

impl FromStr for PortPool {
	type Err = PortPoolError;

	fn from_str(value: &str) -> Result<Self, PortPoolError> {
		let invalid = || PortPoolError(value.to_owned());
		let (start, end) = value.split_once('-').ok_or_else(invalid)?;
		let start = start.trim().parse::<u16>().map_err(|_| invalid())?;
		let end = end.trim().parse::<u16>().map_err(|_| invalid())?;
		let pool = Self { start, end };
		if pool.is_empty() {
			return Err(invalid());
		}
		Ok(pool)
	}
}

impl TryFrom<String> for PortPool {
	type Error = PortPoolError;

	fn try_from(value: String) -> Result<Self, PortPoolError> {
		value.parse()
	}
}

impl From<PortPool> for String {
	fn from(pool: PortPool) -> String {
		pool.to_string()
	}
}

impl fmt::Display for PortPool {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(f, "{}-{}", self.start, self.end)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn parses_and_prints() {
		let pool: PortPool = "30000-30009".parse().unwrap();
		assert_eq!(pool, PortPool { start: 30000, end: 30009 });
		assert_eq!(pool.len(), 10);
		assert_eq!(pool.to_string(), "30000-30009");
		assert!("30009-30000".parse::<PortPool>().is_err());
		assert!("0-10".parse::<PortPool>().is_err());
		assert!("30000".parse::<PortPool>().is_err());
	}

	#[test]
	fn picks_the_lowest_free_ports() {
		let pool = PortPool { start: 100, end: 105 };
		let taken = BTreeSet::from([100, 102]);
		assert_eq!(pool.pick(&taken, 3), Some(vec![101, 103, 104]));
		assert_eq!(pool.pick(&taken, 4), Some(vec![101, 103, 104, 105]));
		assert_eq!(pool.pick(&taken, 5), None);
		assert_eq!(pool.pick(&taken, 0), Some(Vec::new()));
	}
}
