use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use futures_util::{StreamExt, stream};
use obsidian_common::{CommonError, Loader, Result};
use reqwest::RequestBuilder;
use serde::Deserialize;

use super::is_server_pack_name;
use crate::http::{self, segment};
use crate::model::{
	Category, CategoryGroup, DependencyKind, Facets, FingerprintMatch, GalleryImage, Project, ProjectDetail, ProjectLinks, ProjectVersion, SearchPage,
	SearchQuery, VersionDependency, VersionFilter,
};
use crate::platform::{ContentPlatform, Kind, Platform};
use crate::render;

const BASE_URL: &str = "https://api.curseforge.com/v1";
const MINECRAFT_GAME_ID: u32 = 432;
const SORT_BY_POPULARITY: u8 = 2;
const SHA1_ALGORITHM: u8 = 1;
const PAGE_SIZE: u32 = 50;
const FINGERPRINT_BATCH: usize = 100;
const ALTERNATE_FETCHES: usize = 8;
const LOADER_NAMES: [&str; 6] = ["forge", "fabric", "quilt", "neoforge", "paper", "purpur"];

pub struct CurseForge {
	http: reqwest::Client,
	api_key: String,
}

impl CurseForge {
	pub fn new(http: reqwest::Client, api_key: &str) -> Self {
		Self {
			http,
			api_key: api_key.to_owned(),
		}
	}

	fn get(&self, path: &str) -> RequestBuilder {
		self.http
			.get(format!("{BASE_URL}/{path}"))
			.header("x-api-key", self.api_key.as_str())
	}

	fn post(&self, path: &str) -> RequestBuilder {
		self.http
			.post(format!("{BASE_URL}/{path}"))
			.header("x-api-key", self.api_key.as_str())
	}

	async fn file(&self, project_id: &str, version_id: &str) -> Result<File> {
		let file: Single<File> =
			http::json(self.get(&format!("mods/{}/files/{}", numeric(project_id)?, numeric(version_id)?))).await?;
		Ok(file.data)
	}

	async fn alternates(&self, project_id: &str, files: &[File]) -> Vec<File> {
		let listed: HashSet<u64> = files.iter().map(|file| file.id).collect();
		let wanted: HashSet<u64> = files
			.iter()
			.filter(|file| file.parent_project_file_id.is_none() && !is_server_file(file))
			.filter_map(alternate_id)
			.filter(|id| !listed.contains(id))
			.collect();
		let fetched: Vec<File> = stream::iter(wanted)
			.map(|id| async move {
				self.file(project_id, &id.to_string())
					.await
					.inspect_err(|error| tracing::warn!(%error, id, "could not fetch a CurseForge alternate file"))
					.ok()
			})
			.buffer_unordered(ALTERNATE_FETCHES)
			.filter_map(|file| async move { file })
			.collect()
			.await;
		usable_alternates(files, fetched)
	}
}

#[async_trait]
impl ContentPlatform for CurseForge {
	fn id(&self) -> Platform {
		Platform::CurseForge
	}

	fn supports(&self, _kind: Kind) -> bool {
		true
	}

	async fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
		if query.loader.is_some_and(Loader::is_proxy) {
			return Ok(SearchPage::default());
		}
		let mut params = vec![
			("gameId", MINECRAFT_GAME_ID.to_string()),
			("classId", class_id(query.kind).to_string()),
			("searchFilter", query.text.clone()),
			("index", query.offset.to_string()),
			("pageSize", query.limit.min(PAGE_SIZE).to_string()),
			("sortField", SORT_BY_POPULARITY.to_string()),
			("sortOrder", "desc".to_owned()),
		];
		if let Some(version) = &query.mc_version {
			params.push(("gameVersion", version.clone()));
		}
		if let Some(category) = query.categories.first() {
			params.push(("categoryId", numeric(category)?.to_owned()));
		}
		if let Some(loader_type) = query.loader.and_then(loader_type) {
			params.push(("modLoaderType", loader_type.to_string()));
		}
		let page: Page<Mod> = http::json(self.get("mods/search").query(&params)).await?;
		Ok(SearchPage {
			total: page.pagination.total_count,
			items: page.data.into_iter().map(to_project).collect(),
		})
	}

	async fn facets(&self, kind: Kind) -> Result<Facets> {
		let code_content = matches!(kind, Kind::Mod | Kind::Plugin);
		let query = [("gameId", MINECRAFT_GAME_ID.to_string()), ("classId", class_id(kind).to_string())];
		let listed: Listed<CategoryItem> = http::json(self.get("categories").query(&query)).await?;
		let categories = listed
			.data
			.into_iter()
			.filter(|category| !category.is_class)
			.map(|category| Category {
				id: category.id.to_string(),
				name: category.name,
			})
			.collect();
		Ok(Facets {
			categories: vec![CategoryGroup {
				header: "categories".to_owned(),
				categories,
			}],
			game_versions: true,
			loaders: code_content,
			environments: false,
			open_source: false,
			exclusions: false,
			multiple: false,
		})
	}

	async fn project(&self, id: &str) -> Result<Project> {
		let project: Single<Mod> = http::json(self.get(&format!("mods/{}", numeric(id)?))).await?;
		Ok(to_project(project.data))
	}

	async fn pack_folder(&self, project_id: &str) -> Result<&'static str> {
		let project: Single<Mod> = http::json(self.get(&format!("mods/{}", numeric(project_id)?))).await?;
		Ok(folder_of(project.data.class_id))
	}

	async fn versions(&self, id: &str, filter: &VersionFilter) -> Result<Vec<ProjectVersion>> {
		let mut params = vec![("pageSize", PAGE_SIZE.to_string())];
		if let Some(version) = &filter.mc_version {
			params.push(("gameVersion", version.clone()));
		}
		if let Some(loader_type) = filter.loader.and_then(loader_type) {
			params.push(("modLoaderType", loader_type.to_string()));
		}
		let page: Page<File> = http::json(self.get(&format!("mods/{}/files", numeric(id)?)).query(&params)).await?;
		let modpack = filter.kind == Some(Kind::Modpack);
		let mut files = page.data;
		if modpack {
			let alternates = self.alternates(id, &files).await;
			files.extend(alternates);
		}
		let mut versions = listing_versions(files, modpack);
		versions.sort_by_key(|version| Reverse(version.published_at));
		Ok(versions)
	}

	async fn detail(&self, id: &str) -> Result<ProjectDetail> {
		let project: Single<Mod> = http::json(self.get(&format!("mods/{}", numeric(id)?))).await?;
		let description: Single<String> = http::json(self.get(&format!("mods/{}/description", numeric(id)?))).await?;
		let item = project.data;
		let gallery = item
			.screenshots
			.iter()
			.map(|shot| GalleryImage {
				url: shot.url.clone(),
				title: shot.title.clone(),
				description: shot.description.clone(),
			})
			.collect();
		let authors = item.authors.iter().map(|author| author.name.clone()).collect();
		let web_url = item.links.website_url.clone();
		let links = ProjectLinks {
			website: web_url.clone(),
			..ProjectLinks::default()
		};
		let published_at = item.date_created;
		let updated_at = item.date_modified;
		Ok(ProjectDetail {
			project: to_project(item),
			body_html: render::html(&description.data),
			gallery,
			links,
			authors,
			license: None,
			categories: Vec::new(),
			game_versions: Vec::new(),
			loaders: Vec::new(),
			followers: None,
			published_at,
			updated_at,
			web_url,
		})
	}

	async fn changelog(&self, project_id: &str, version_id: &str) -> Result<Option<String>> {
		let changelog: Single<String> = http::json(self.get(&format!(
			"mods/{}/files/{}/changelog",
			numeric(project_id)?,
			numeric(version_id)?
		)))
		.await?;
		Ok(Some(render::html(&changelog.data)))
	}

	async fn server_pack(&self, project_id: &str, version_id: &str) -> Result<Option<ProjectVersion>> {
		let main = self.file(project_id, version_id).await?;
		if let Some(server_pack) = main.server_pack_file_id {
			return Ok(Some(self.version(project_id, &server_pack.to_string()).await?));
		}
		if let Some(alternate) = alternate_id(&main) {
			let file = self.file(project_id, &alternate.to_string()).await?;
			if let Some(file) = usable_alternates(std::slice::from_ref(&main), vec![file]).pop() {
				return Ok(Some(to_version(file, false)));
			}
		}
		let Some(mc_version) = mc_versions_of(&main.game_versions).into_iter().next() else {
			return Ok(None);
		};
		let params = vec![("gameVersion", mc_version), ("pageSize", PAGE_SIZE.to_string())];
		let page: Page<File> = http::json(self.get(&format!("mods/{}/files", numeric(project_id)?)).query(&params)).await?;
		let mut files = page.data;
		Ok(server_file_index(&main, &files).map(|index| to_version(files.swap_remove(index), false)))
	}

	async fn version(&self, project_id: &str, version_id: &str) -> Result<ProjectVersion> {
		let file = self.file(project_id, version_id).await?;
		let has_server_pack = file.server_pack_file_id.is_some();
		Ok(to_version(file, has_server_pack))
	}

	async fn lookup_fingerprints(&self, fingerprints: &[u32]) -> Result<Vec<FingerprintMatch>> {
		let mut matches = Vec::new();
		for chunk in fingerprints.chunks(FINGERPRINT_BATCH) {
			let body = serde_json::json!({ "fingerprints": chunk });
			let found: Single<FingerprintResult> =
				http::json(self.post(&format!("fingerprints/{MINECRAFT_GAME_ID}")).json(&body)).await?;
			matches.extend(found.data.exact_matches.into_iter().filter_map(|hit| {
				let fingerprint = u32::try_from(hit.file.file_fingerprint).ok()?;
				chunk.contains(&fingerprint).then(|| FingerprintMatch {
					fingerprint,
					project_id: hit.id.to_string(),
					version_id: hit.file.id.to_string(),
				})
			}));
		}
		Ok(matches)
	}
}

#[derive(Deserialize)]
struct Page<T> {
	data: Vec<T>,
	pagination: Pagination,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
	total_count: u64,
}

#[derive(Deserialize)]
struct Listed<T> {
	data: Vec<T>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CategoryItem {
	id: u64,
	name: String,
	#[serde(default)]
	is_class: bool,
}

#[derive(Deserialize)]
struct Single<T> {
	data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FingerprintResult {
	#[serde(default)]
	exact_matches: Vec<FingerprintHit>,
}

#[derive(Deserialize)]
struct FingerprintHit {
	id: u64,
	file: File,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mod {
	id: u64,
	name: String,
	slug: String,
	summary: String,
	download_count: f64,
	class_id: u32,
	logo: Option<Logo>,
	#[serde(default)]
	screenshots: Vec<Screenshot>,
	#[serde(default)]
	links: Links,
	#[serde(default)]
	authors: Vec<Author>,
	#[serde(default)]
	date_created: Option<DateTime<Utc>>,
	#[serde(default)]
	date_modified: Option<DateTime<Utc>>,
}

#[derive(Deserialize)]
struct Screenshot {
	url: String,
	#[serde(default)]
	title: Option<String>,
	#[serde(default)]
	description: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
	#[serde(default)]
	website_url: Option<String>,
}

#[derive(Deserialize)]
struct Author {
	name: String,
}

#[derive(Deserialize)]
struct Logo {
	url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
	id: u64,
	mod_id: u64,
	display_name: String,
	file_name: String,
	file_date: DateTime<Utc>,
	game_versions: Vec<String>,
	download_url: Option<String>,
	hashes: Vec<Hash>,
	is_server_pack: Option<bool>,
	server_pack_file_id: Option<u64>,
	parent_project_file_id: Option<u64>,
	alternate_file_id: Option<u64>,
	#[serde(default)]
	release_type: u8,
	#[serde(default)]
	download_count: f64,
	#[serde(default)]
	dependencies: Vec<FileDependency>,
	#[serde(default)]
	file_fingerprint: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDependency {
	mod_id: u64,
	relation_type: u8,
}

#[derive(Deserialize)]
struct Hash {
	value: String,
	algo: u8,
}

fn numeric(value: &str) -> Result<&str> {
	let id = segment(value)?;
	if id.bytes().all(|byte| byte.is_ascii_digit()) {
		Ok(id)
	} else {
		Err(CommonError::Invalid(format!("invalid CurseForge id '{value}'")))
	}
}

fn class_id(kind: Kind) -> u32 {
	match kind {
		Kind::Mod => 6,
		Kind::Plugin => 5,
		Kind::Modpack => 4471,
		Kind::ResourcePack => 12,
		Kind::World => 17,
		Kind::DataPack => 6945,
	}
}

fn folder_of(class_id: u32) -> &'static str {
	match class_id {
		12 => "resourcepacks",
		6552 => "shaderpacks",
		_ => "mods",
	}
}

fn kind_of(class_id: u32) -> Kind {
	match class_id {
		5 => Kind::Plugin,
		4471 => Kind::Modpack,
		12 => Kind::ResourcePack,
		17 => Kind::World,
		6945 => Kind::DataPack,
		_ => Kind::Mod,
	}
}

fn loader_type(loader: Loader) -> Option<u8> {
	match loader {
		Loader::Forge => Some(1),
		Loader::Fabric => Some(4),
		Loader::Quilt => Some(5),
		Loader::NeoForge => Some(6),
		_ => None,
	}
}

fn to_project(item: Mod) -> Project {
	Project {
		platform: Platform::CurseForge,
		id: item.id.to_string(),
		slug: item.slug,
		name: item.name,
		summary: item.summary,
		icon_url: item.logo.map(|logo| logo.url),
		banner_url: item.screenshots.into_iter().next().map(|screenshot| screenshot.url),
		downloads: item.download_count as u64,
		kind: kind_of(item.class_id),
		client_side: None,
		server_side: None,
	}
}

fn to_version(file: File, has_server_pack: bool) -> ProjectVersion {
	let sha1 = file
		.hashes
		.iter()
		.find(|hash| hash.algo == SHA1_ALGORITHM)
		.map(|hash| hash.value.clone());
	let mc_versions = mc_versions_of(&file.game_versions);
	let loaders = loaders_of(&file.game_versions);
	let dependencies = file
		.dependencies
		.iter()
		.map(|dependency| VersionDependency {
			project_id: Some(dependency.mod_id.to_string()),
			version_id: None,
			kind: relation_kind(dependency.relation_type),
		})
		.collect();
	ProjectVersion {
		id: file.id.to_string(),
		project_id: file.mod_id.to_string(),
		name: file.display_name.clone(),
		version_number: file.display_name,
		mc_versions,
		loaders,
		file_name: file.file_name,
		download_url: file.download_url,
		sha1,
		sha256: None,
		published_at: file.file_date,
		has_server_pack,
		channel: channel_of(file.release_type).to_owned(),
		downloads: file.download_count as u64,
		dependencies,
	}
}

fn channel_of(release_type: u8) -> &'static str {
	match release_type {
		2 => "beta",
		3 => "alpha",
		_ => "release",
	}
}

fn relation_kind(relation_type: u8) -> DependencyKind {
	match relation_type {
		1 | 6 => DependencyKind::Embedded,
		3 => DependencyKind::Required,
		5 => DependencyKind::Incompatible,
		_ => DependencyKind::Optional,
	}
}

fn listing_versions(files: Vec<File>, modpack: bool) -> Vec<ProjectVersion> {
	let mut servers = HashMap::new();
	let mut server_ids = HashSet::new();
	for main in files.iter().filter(|file| file.parent_project_file_id.is_none() && !is_server_file(file)) {
		if let Some(index) = server_file_index(main, &files) {
			servers.insert(main.id, files[index].id);
		}
		server_ids.extend(
			files
				.iter()
				.filter(|file| file.id != main.id && same_build(main, file) && server_rank(main, file).is_some())
				.map(|file| file.id),
		);
	}
	files
		.into_iter()
		.filter(|file| !(modpack && (file.is_server_pack == Some(true) || server_ids.contains(&file.id))))
		.map(|file| {
			let has_server_pack = file.server_pack_file_id.is_some() || servers.contains_key(&file.id);
			to_version(file, has_server_pack)
		})
		.collect()
}

fn alternate_id(file: &File) -> Option<u64> {
	file.alternate_file_id.filter(|id| *id != 0)
}

fn usable_alternates(files: &[File], fetched: Vec<File>) -> Vec<File> {
	fetched
		.into_iter()
		.filter(|alternate| {
			files.iter().any(|main| {
				main.parent_project_file_id.is_none()
					&& alternate_id(main) == Some(alternate.id)
					&& server_rank(main, alternate).is_some()
					&& same_build(main, alternate)
			})
		})
		.collect()
}

fn server_file_index(main: &File, files: &[File]) -> Option<usize> {
	files
		.iter()
		.enumerate()
		.filter(|(_, file)| file.id != main.id && same_build(main, file))
		.filter_map(|(index, file)| Some((server_rank(main, file)?, Reverse(file.file_date), index)))
		.min()
		.map(|(_, _, index)| index)
}

fn server_rank(main: &File, file: &File) -> Option<u8> {
	if file.is_server_pack == Some(true) {
		return Some(0);
	}
	if !is_server_pack_name(&file.file_name) {
		return None;
	}
	if file.parent_project_file_id == Some(main.id) || main.alternate_file_id == Some(file.id) {
		return Some(1);
	}
	version_token(&main.display_name)
		.filter(|token| file.file_name.contains(*token))
		.map(|_| 2)
}

fn is_server_file(file: &File) -> bool {
	file.is_server_pack == Some(true) || is_server_pack_name(&file.file_name)
}

fn same_build(main: &File, file: &File) -> bool {
	let main_loaders = loaders_of(&main.game_versions);
	shares(&mc_versions_of(&main.game_versions), &mc_versions_of(&file.game_versions))
		&& (main_loaders.is_empty() || shares(&main_loaders, &loaders_of(&file.game_versions)))
}

fn version_token(display_name: &str) -> Option<&str> {
	display_name
		.split_whitespace()
		.rev()
		.find(|token| token.contains('.') && token.bytes().any(|byte| byte.is_ascii_digit()))
}

fn mc_versions_of(game_versions: &[String]) -> Vec<String> {
	game_versions
		.iter()
		.filter(|value| value.starts_with(|c: char| c.is_ascii_digit()))
		.cloned()
		.collect()
}

fn loaders_of(game_versions: &[String]) -> Vec<String> {
	game_versions
		.iter()
		.map(|name| name.to_ascii_lowercase())
		.filter(|name| LOADER_NAMES.contains(&name.as_str()))
		.collect()
}

fn shares(left: &[String], right: &[String]) -> bool {
	left.iter().any(|value| right.contains(value))
}

#[cfg(test)]
mod tests;
