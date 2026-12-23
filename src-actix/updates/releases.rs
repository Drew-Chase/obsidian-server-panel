use chrono::{DateTime, Utc};
use color_eyre::Result;
use color_eyre::eyre::eyre;
use reqwest::StatusCode;
use reqwest::header::{ACCEPT, ETAG, IF_NONE_MATCH};
use semver::Version;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 20;
const GITHUB_JSON: &str = "application/vnd.github+json";
const RELEASE_PAGE: &str = "https://github.com/Drew-Chase/obsidian-server-panel/releases/tag";

#[derive(Debug, Deserialize)]
struct GithubRelease {
	tag_name: String,
	#[serde(default)]
	body: Option<String>,
	#[serde(default)]
	draft: bool,
	#[serde(default)]
	prerelease: bool,
	#[serde(default)]
	published_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Release {
	#[serde(skip)]
	pub number: Version,
	pub version: String,
	pub published_at: Option<DateTime<Utc>>,
	/// The release notes as sanitised HTML.
	pub html: String,
	/// The release's page on GitHub.
	pub url: String,
	/// Newer than the running panel.
	pub newer: bool,
}

pub enum Fetched {
	Unchanged,
	Changed { releases: Vec<Release>, etag: Option<String> },
}

/// Reads every published release, newest version first. `etag` is the first page's tag from the last read.
pub async fn fetch(client: &reqwest::Client, url: &str, etag: Option<&str>, current: &Version) -> Result<Fetched> {
	let mut request = page_request(client, url, 1);
	if let Some(etag) = etag {
		request = request.header(IF_NONE_MATCH, etag);
	}
	let response = request.send().await?;
	if response.status() == StatusCode::NOT_MODIFIED {
		return Ok(Fetched::Unchanged);
	}
	let response = response.error_for_status()?;
	let etag = response.headers().get(ETAG).and_then(|value| value.to_str().ok()).map(str::to_owned);
	let mut page: Vec<GithubRelease> = response.json().await?;
	let mut found = Vec::new();
	let mut number = 1;
	loop {
		let full = page.len() >= PAGE_SIZE;
		found.append(&mut page);
		if !full || number >= MAX_PAGES {
			break;
		}
		number += 1;
		page = page_request(client, url, number).send().await?.error_for_status()?.json().await?;
	}
	let current = current.clone();
	let releases = tokio::task::spawn_blocking(move || published(found, &current)).await.map_err(|error| eyre!("release notes could not be rendered: {error}"))?;
	Ok(Fetched::Changed { releases, etag })
}

fn page_request(client: &reqwest::Client, url: &str, page: usize) -> reqwest::RequestBuilder {
	client
		.get(url)
		.query(&[("per_page", PAGE_SIZE), ("page", page)])
		.header(ACCEPT, GITHUB_JSON)
		.header("X-GitHub-Api-Version", "2022-11-28")
}

fn published(found: Vec<GithubRelease>, current: &Version) -> Vec<Release> {
	let mut releases: Vec<Release> = found.into_iter().filter(|release| !release.draft && !release.prerelease).filter_map(|release| release.render(current)).collect();
	releases.sort_by(|a, b| b.number.cmp(&a.number));
	releases.dedup_by(|a, b| a.number == b.number);
	releases
}

impl GithubRelease {
	fn render(self, current: &Version) -> Option<Release> {
		let number = parse_version(&self.tag_name).filter(|version| version.pre.is_empty())?;
		Some(Release {
			version: number.to_string(),
			published_at: self.published_at,
			html: obsidian_content::render::markdown(notes(self.body.as_deref().unwrap_or_default(), &number)),
			url: format!("{RELEASE_PAGE}/{}", self.tag_name),
			newer: number > *current,
			number,
		})
	}
}

/// Keep a Changelog notes open with a heading such as `## [0.4.2] - 2026-12-19`, which the page already shows.
fn notes<'a>(body: &'a str, version: &Version) -> &'a str {
	let body = body.trim_start();
	let (first, rest) = body.split_once('\n').unwrap_or((body, ""));
	let repeats_version = first.starts_with('#') && first.contains(&version.to_string());
	if repeats_version { rest } else { body }
}

pub fn parse_version(text: &str) -> Option<Version> {
	let text = text.trim();
	Version::parse(text.strip_prefix(['v', 'V']).unwrap_or(text)).ok()
}
