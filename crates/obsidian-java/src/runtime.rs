use std::path::PathBuf;

use chrono::{DateTime, Utc};
use obsidian_common::CommonError;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum JavaSource {
	Piston,
	System,
}

impl JavaSource {
	pub fn as_str(self) -> &'static str {
		match self {
			Self::Piston => "piston",
			Self::System => "system",
		}
	}

	fn parse(value: &str) -> Option<Self> {
		match value {
			"piston" => Some(Self::Piston),
			"system" => Some(Self::System),
			_ => None,
		}
	}
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct JavaRuntime {
	pub id: i64,
	pub source: JavaSource,
	pub component: Option<String>,
	pub version: String,
	#[schema(value_type = String)]
	pub path: PathBuf,
	pub arch: String,
	pub installed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct JavaRequirement {
	pub component: String,
	pub major_version: u8,
}

#[derive(sqlx::FromRow)]
pub(crate) struct JavaRow {
	id: i64,
	source: String,
	component: Option<String>,
	version: String,
	path: String,
	arch: String,
	installed_at: i64,
}

impl TryFrom<JavaRow> for JavaRuntime {
	type Error = CommonError;

	fn try_from(row: JavaRow) -> Result<Self, Self::Error> {
		let source = JavaSource::parse(&row.source)
			.ok_or_else(|| CommonError::Other(format!("unknown java source '{}'", row.source)))?;
		Ok(Self {
			id: row.id,
			source,
			component: row.component,
			version: row.version,
			path: PathBuf::from(row.path),
			arch: row.arch,
			installed_at: DateTime::from_timestamp(row.installed_at, 0).unwrap_or_default(),
		})
	}
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AvailableJava {
	pub component: String,
	pub version: String,
	pub installed: bool,
}

pub fn major_of_version(version: &str) -> Option<u8> {
	let mut numbers = version.split(|ch: char| !ch.is_ascii_digit()).filter(|part| !part.is_empty());
	let first: u8 = numbers.next()?.parse().ok()?;
	if first == 1 { numbers.next()?.parse().ok() } else { Some(first) }
}

/// The oldest Mojang runtime that is at least `major`. Java 25 is the newest one Mojang ships.
pub fn component_for_major(major: u8) -> &'static str {
	match major {
		0..=8 => "jre-legacy",
		9..=17 => "java-runtime-gamma",
		18..=21 => "java-runtime-delta",
		_ => "java-runtime-epsilon",
	}
}

impl JavaRuntime {
	pub fn major(&self) -> Option<u8> {
		major_of_version(&self.version)
	}
}

#[cfg(test)]
mod tests {
	use super::{component_for_major, major_of_version};

	#[test]
	fn reads_the_major_from_both_version_schemes() {
		assert_eq!(major_of_version("1.8.0_392"), Some(8));
		assert_eq!(major_of_version("17.0.2"), Some(17));
		assert_eq!(major_of_version("21"), Some(21));
		assert_eq!(major_of_version("25-ea"), Some(25));
		assert_eq!(major_of_version("garbage"), None);
	}

	#[test]
	fn a_minimum_java_maps_to_the_oldest_runtime_that_meets_it() {
		assert_eq!(component_for_major(8), "jre-legacy");
		assert_eq!(component_for_major(11), "java-runtime-gamma");
		assert_eq!(component_for_major(17), "java-runtime-gamma");
		assert_eq!(component_for_major(21), "java-runtime-delta");
		assert_eq!(component_for_major(25), "java-runtime-epsilon");
	}
}
