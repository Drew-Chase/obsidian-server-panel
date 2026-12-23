use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldMapStatus {
	/// The built-in map is turned on for this instance.
	pub enabled: bool,
	/// A render for this instance is running right now.
	pub rendering: bool,
	/// How far the running render is, in words, such as "Rendering 12 of 80 regions".
	pub progress: Option<String>,
	pub last_error: Option<String>,
	pub pack_key: Option<String>,
	/// Unix seconds of the last full pass.
	pub last_full_pass: Option<i64>,
	/// Regions rendered so far, across every dimension.
	pub regions: usize,
	/// Unix milliseconds of the last render that drew a region. It changes whenever the map changes.
	pub revision: i64,
	pub dimensions: Vec<WorldMapDimensionStatus>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldMapDimensionStatus {
	pub id: String,
	pub folder: String,
	pub regions: usize,
}
