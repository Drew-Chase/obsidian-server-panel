//! The blocking half of a render: finds the regions that need drawing, loads the pack and draws them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use chrono::Utc;
use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_worldmap::atlas::Atlas;
use obsidian_worldmap::atomic;
use obsidian_worldmap::level::{discover, has_ceiling, spawn_column};
use obsidian_worldmap::render::Renderer;
use obsidian_worldmap::tiles::encode_png;
use rayon::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::background::pool;
use crate::pacing::Pacer;
use crate::pack_cache::PackCache;
use crate::state::{RegionState, RenderState, save_blocking};
use crate::tables::DimensionTables;
use crate::viewers::{Viewer, Viewers};

pub const OUTPUT_FOLDER: &str = "obsidian-map";
/// Raised whenever the renderer draws differently, so existing maps redraw in full instead of mixing old and new output.
const RENDERER_VERSION: u32 = 12;
const COOLDOWN_SECS: i64 = 60;
const REGION_BLOCKS: i32 = 512;
/// The region to the south shades its first row against this one, so it is drawn again with it.
const SHADED_AGAINST: (i32, i32) = (0, 1);

/// Least to most thorough, so queued requests can be merged by taking the larger one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BuildMode {
	/// Regions whose files changed since their last render, each at most once a minute.
	Watch,
	/// Regions whose files changed since they were rendered.
	Changed,
	/// Every region.
	Full,
}

pub struct Sources {
	pub client_jar: PathBuf,
	pub server_jar: PathBuf,
	pub mod_jars: Vec<PathBuf>,
	pub blocks_report: PathBuf,
}

impl Sources {
	/// The key of the pack these sources make, so a render and a later detail draw can tell whether they agree.
	pub fn pack_key(&self, mc_version: &str) -> Result<String> {
		let mut inputs: Vec<&Path> = vec![self.client_jar.as_path(), self.server_jar.as_path(), self.blocks_report.as_path()];
		inputs.extend(self.mod_jars.iter().map(PathBuf::as_path));
		pack_key(mc_version, &inputs)
	}
}

pub struct Job {
	pub instance_dir: PathBuf,
	pub level_name: String,
	pub mode: BuildMode,
	pub pack_key: String,
	pub sources: Sources,
	pub state: RenderState,
	pub instance: InstanceId,
	pub packs: Arc<PackCache>,
	pub pacer: Pacer,
	pub viewers: Arc<Viewers>,
}

pub struct Outcome {
	pub state: RenderState,
	pub rendered: usize,
	pub failed: Vec<String>,
}

pub(crate) struct Pending {
	pub(crate) key: String,
	pub(crate) dimension_dir: PathBuf,
	pub(crate) region_path: PathBuf,
	/// The modification time in seconds that a render records. It is one second early when the file changed in the check's own second.
	pub(crate) source_modified: i64,
	pub(crate) folder: String,
	pub(crate) region: (i32, i32),
}

/// `progress` answers whether to go on. Stopping early keeps the regions that are done.
///
/// Regions are drawn a batch at a time on the map pool, nearest the viewers first. Each batch is published as soon as it is
/// drawn and the state is saved with it, so the map fills in while the render runs.
pub fn run(job: Job, progress: &mut dyn FnMut(f32, String) -> bool) -> Result<Outcome> {
	let map_dir = job.instance_dir.join(OUTPUT_FOLDER);
	let mut state = job.state;
	let pack_changed = state.pack_key.as_deref() != Some(job.pack_key.as_str());
	let mode = if pack_changed { BuildMode::Full } else { job.mode };
	if pack_changed {
		state.regions.clear();
		state.failed.clear();
	}
	let now = Utc::now().timestamp();
	let mut remaining = pending_regions(&job.instance_dir, &job.level_name, &state, mode, now)?;
	state.pack_key = Some(job.pack_key.clone());
	if remaining.is_empty() {
		return Ok(Outcome { state, rendered: 0, failed: Vec::new() });
	}

	progress(0.0, "Loading the assets".into());
	let pack = job.packs.get(job.instance, &job.pack_key, &job.sources)?;
	let renderer = Renderer::new(&pack.pack);
	write_pack(&map_dir, &job.pack_key, renderer.atlas())?;
	if mode == BuildMode::Full {
		state.last_full_pass = Some(now);
	}
	let first_render = state.regions.is_empty();
	let spawn = spawn_column(&job.instance_dir, &job.level_name).map_or((0, 0), |(x, z)| (x.div_euclid(REGION_BLOCKS), z.div_euclid(REGION_BLOCKS)));
	let total = remaining.len();
	let mut tables: HashMap<PathBuf, DimensionTables> = HashMap::new();
	let mut failed = Vec::new();
	let mut rendered = 0;
	while !remaining.is_empty() {
		let done = total - remaining.len();
		if !progress(done as f32 / total as f32, format!("Rendering {done} of {total} regions")) {
			break;
		}
		let views = job.viewers.active(job.instance);
		let batch = take_batch(&mut remaining, &views, spawn, pool().current_num_threads());
		for item in &batch {
			if !tables.contains_key(&item.dimension_dir) {
				tables.insert(item.dimension_dir.clone(), DimensionTables::open(&item.dimension_dir)?);
			}
		}
		let paced = views.is_empty() && !first_render;
		let drawn: Vec<_> = pool().install(|| {
			batch
				.par_iter()
				.map(|item| {
					if paced {
						job.pacer.wait_turn();
					}
					renderer.render_region(&item.region_path, &item.dimension_dir, has_ceiling(&item.folder), tables[&item.dimension_dir].shared())
				})
				.collect()
		});
		for item in &batch {
			if let Some(dimension) = tables.get_mut(&item.dimension_dir) {
				dimension.flush(&pack.pack, renderer.atlas())?;
			}
		}
		for (item, region) in batch.into_iter().zip(drawn) {
			match region.and_then(|region| region.publish(&item.dimension_dir)) {
				Ok(_) => {
					state.failed.remove(&item.key);
					state.regions.insert(
						item.key,
						RegionState {
							source_modified: item.source_modified,
							rendered_at: Utc::now().timestamp(),
						},
					);
					rendered += 1;
				}
				Err(error) => {
					state.failed.insert(item.key.clone(), item.source_modified);
					failed.push(format!("{}: {error}", item.key));
				}
			}
		}
		state.revision = Utc::now().timestamp_millis();
		save_blocking(&map_dir, &state)?;
	}
	Ok(Outcome { state, rendered, failed })
}

/// Takes the `size` pending regions that are nearest a view, so the regions being looked at are drawn first. Regions of other
/// dimensions wait until the viewed dimension has none left. With no view, the regions around the world spawn come first.
pub(crate) fn take_batch(remaining: &mut Vec<Pending>, views: &[Viewer], spawn: (i32, i32), size: usize) -> Vec<Pending> {
	remaining.sort_by_cached_key(|item| std::cmp::Reverse(focus_rank(item, views, spawn)));
	let keep = remaining.len().saturating_sub(size.max(1));
	let mut batch = remaining.split_off(keep);
	batch.reverse();
	batch
}

fn focus_rank(item: &Pending, views: &[Viewer], spawn: (i32, i32)) -> (bool, i64) {
	let distance = |(x, z): (i32, i32)| {
		let dx = i64::from(item.region.0) - i64::from(x);
		let dz = i64::from(item.region.1) - i64::from(z);
		dx * dx + dz * dz
	};
	views
		.iter()
		.map(|view| (view.folder != item.folder, distance(view.region)))
		.min()
		.unwrap_or((false, distance(spawn)))
}

/// Names the pack by everything its renders depend on, so a new client, server, block report or mod set starts a full pass.
pub fn pack_key(mc_version: &str, files: &[&Path]) -> Result<String> {
	let mut hasher = Sha256::new();
	hasher.update(format!("renderer {RENDERER_VERSION}\n").as_bytes());
	hasher.update(mc_version.as_bytes());
	for path in files {
		let metadata = fs::metadata(path)?;
		let modified = metadata
			.modified()
			.ok()
			.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
			.map_or(0, |duration| duration.as_secs() as i64);
		hasher.update(format!("\n{}|{}|{modified}", path.display(), metadata.len()).as_bytes());
	}
	Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Dimension ids such as `minecraft:overworld` become folder names such as `minecraft_overworld`.
pub fn dimension_folder(id: &str) -> String {
	id.replace([':', '/'], "_")
}

/// Regions due for a render. A tile's first row is shaded against the region to its north, so the southern neighbour of a
/// due region is due as well.
pub(crate) fn pending_regions(
	instance_dir: &Path,
	level_name: &str,
	state: &RenderState,
	mode: BuildMode,
	now: i64,
) -> Result<Vec<Pending>> {
	let mut pending = Vec::new();
	for dimension in discover(instance_dir, level_name).map_err(other)? {
		let folder = dimension_folder(&dimension.id);
		let dimension_dir = instance_dir.join(OUTPUT_FOLDER).join(&folder);
		let mut files: BTreeMap<(i32, i32), (PathBuf, i64)> = BTreeMap::new();
		let mut due = BTreeSet::new();
		for (region_path, x, z) in region_files(&dimension.region_dir)? {
			let Ok(metadata) = fs::metadata(&region_path) else { continue };
			let modified = metadata
				.modified()
				.ok()
				.and_then(|time| time.duration_since(UNIX_EPOCH).ok())
				.map_or(0, |duration| duration.as_secs() as i64);
			let recorded = modified.min(now - 1);
			let key = format!("{folder}/r.{x}.{z}");
			let previous = state.regions.get(&key).copied();
			let changed = match mode {
				BuildMode::Full => true,
				BuildMode::Changed => previous.is_none_or(|rendered| rendered.source_modified != modified),
				BuildMode::Watch => {
					previous.is_none_or(|rendered| rendered.source_modified != modified && now - rendered.rendered_at >= COOLDOWN_SECS)
				}
			};
			let failed_on_this_file = mode != BuildMode::Full && state.failed.get(&key) == Some(&modified);
			if changed && !failed_on_this_file {
				due.insert((x, z));
			}
			files.insert((x, z), (region_path, recorded));
		}
		let shaded: Vec<(i32, i32)> = due.iter().map(|&(x, z)| (x + SHADED_AGAINST.0, z + SHADED_AGAINST.1)).collect();
		due.extend(shaded);
		for ((x, z), (region_path, source_modified)) in files {
			if due.contains(&(x, z)) {
				pending.push(Pending {
					key: format!("{folder}/r.{x}.{z}"),
					folder: folder.clone(),
					region: (x, z),
					dimension_dir: dimension_dir.clone(),
					region_path,
					source_modified,
				});
			}
		}
	}
	Ok(pending)
}

fn region_files(dir: &Path) -> Result<Vec<(PathBuf, i32, i32)>> {
	let Ok(entries) = fs::read_dir(dir) else { return Ok(Vec::new()) };
	let mut files = Vec::new();
	for entry in entries {
		let path = entry?.path();
		let Some((x, z)) = path.file_name().and_then(|name| name.to_str()).and_then(parse_region_name) else { continue };
		files.push((path, x, z));
	}
	files.sort_by_key(|(_, x, z)| (*x, *z));
	Ok(files)
}

fn parse_region_name(name: &str) -> Option<(i32, i32)> {
	let mut parts = name.strip_prefix("r.")?.strip_suffix(".mca")?.split('.');
	let x = parts.next()?.parse().ok()?;
	let z = parts.next()?.parse().ok()?;
	parts.next().is_none().then_some((x, z))
}

fn write_pack(map_dir: &Path, pack_key: &str, atlas: &Atlas) -> Result<()> {
	let dir = map_dir.join("pack");
	atomic::write(&dir.join("atlas.png"), encode_png(atlas.image()).map_err(other)?)?;
	let (atlas_width, atlas_height) = atlas.image().dimensions();
	let manifest = json!({
		"packKey": pack_key,
		"atlas": "pack/atlas.png",
		"atlasWidth": atlas_width,
		"atlasHeight": atlas_height,
	});
	atomic::write(&dir.join("manifest.json"), serde_json::to_vec(&manifest)?)?;
	Ok(())
}

pub(crate) fn other(error: impl Display) -> CommonError {
	CommonError::Other(error.to_string())
}
