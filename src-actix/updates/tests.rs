use std::time::Duration;

use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::Method;
use super::check::notice;
use super::feed::Feed;
use super::releases::{PAGE_SIZE, parse_version};
use super::routes::page;

const RELEASES_PATH: &str = "/releases";
const TAG: &str = "\"first\"";

fn release(tag: &str) -> Value {
	json!({
		"tag_name": tag,
		"body": format!("### Added\n\n- Notes of {tag}"),
		"draft": false,
		"prerelease": false,
		"published_at": "2026-12-01T10:00:00Z"
	})
}

fn feed(server: &MockServer, current: &str) -> Feed {
	let current = parse_version(current).expect("a test version");
	Feed::new(reqwest::Client::new(), format!("{}{RELEASES_PATH}", server.uri()), current)
}

async fn serving(releases: Value) -> MockServer {
	let server = MockServer::start().await;
	Mock::given(method("GET")).and(path(RELEASES_PATH)).respond_with(ResponseTemplate::new(200).set_body_json(releases)).mount(&server).await;
	server
}

fn versions(feed: &Feed) -> Vec<String> {
	let snapshot = feed.snapshot().expect("a checked feed");
	snapshot.releases.iter().map(|release| release.version.clone()).collect()
}

#[tokio::test]
async fn releases_are_ordered_by_version_not_by_position() {
	let server = serving(json!([release("v0.4.0"), release("v0.10.0"), release("0.9.1"), release("v0.4.2")])).await;
	let feed = feed(&server, "0.9.1");
	let snapshot = feed.refresh(Duration::ZERO).await.unwrap();

	assert_eq!(versions(&feed), ["0.10.0", "0.9.1", "0.4.2", "0.4.0"]);
	assert_eq!(snapshot.releases.iter().map(|release| release.newer).collect::<Vec<_>>(), [true, false, false, false]);
	assert_eq!(snapshot.latest().unwrap().version, "0.10.0");
	assert!(snapshot.update_available());
	assert_eq!(snapshot.releases[0].url, "https://github.com/Drew-Chase/obsidian-server-panel/releases/tag/v0.10.0");
}

#[tokio::test]
async fn the_running_version_as_the_newest_is_no_update() {
	let server = serving(json!([release("v0.4.2"), release("v0.4.1")])).await;
	let snapshot = feed(&server, "0.4.2").refresh(Duration::ZERO).await.unwrap();

	assert!(!snapshot.update_available());
}

#[tokio::test]
async fn drafts_pre_releases_and_other_tags_are_left_out() {
	let mut draft = release("v2.0.0");
	draft["draft"] = json!(true);
	let mut flagged = release("v1.5.0");
	flagged["prerelease"] = json!(true);
	let server = serving(json!([draft, flagged, release("v1.4.0-rc.1"), release("nightly"), release("v1.3.0")])).await;
	let feed = feed(&server, "1.0.0");
	feed.refresh(Duration::ZERO).await.unwrap();

	assert_eq!(versions(&feed), ["1.3.0"]);
}

#[tokio::test]
async fn an_unchanged_list_is_answered_from_the_cache() {
	let server = MockServer::start().await;
	Mock::given(method("GET"))
		.and(path(RELEASES_PATH))
		.and(header("if-none-match", TAG))
		.respond_with(ResponseTemplate::new(304))
		.with_priority(1)
		.expect(1)
		.mount(&server)
		.await;
	Mock::given(method("GET"))
		.and(path(RELEASES_PATH))
		.respond_with(ResponseTemplate::new(200).insert_header("etag", TAG).set_body_json(json!([release("v1.1.0")])))
		.expect(1)
		.mount(&server)
		.await;
	let feed = feed(&server, "1.0.0");

	let first = feed.refresh(Duration::ZERO).await.unwrap();
	let kept = feed.current(Duration::from_secs(3600)).await.unwrap();
	let second = feed.refresh(Duration::ZERO).await.unwrap();

	assert_eq!(kept.checked_at, first.checked_at);
	assert_eq!(versions(&feed), ["1.1.0"]);
	assert!(second.checked_at >= first.checked_at);
	assert!(second.update_available());
}

#[tokio::test]
async fn every_page_is_read() {
	let first: Vec<Value> = (1..=PAGE_SIZE).map(|minor| release(&format!("v1.{minor}.0"))).collect();
	let server = MockServer::start().await;
	for (number, body) in [("1", json!(first)), ("2", json!([release("v0.9.0"), release("v0.8.0")]))] {
		Mock::given(method("GET"))
			.and(path(RELEASES_PATH))
			.and(query_param("per_page", PAGE_SIZE.to_string()))
			.and(query_param("page", number))
			.respond_with(ResponseTemplate::new(200).set_body_json(body))
			.expect(1)
			.mount(&server)
			.await;
	}
	let feed = feed(&server, "1.0.0");
	let snapshot = feed.refresh(Duration::ZERO).await.unwrap();

	assert_eq!(snapshot.releases.len(), PAGE_SIZE + 2);
	assert_eq!(snapshot.latest().unwrap().version, format!("1.{PAGE_SIZE}.0"));
	assert_eq!(snapshot.releases.last().unwrap().version, "0.8.0");
}

#[tokio::test]
async fn release_notes_are_sanitised_html() {
	let mut hostile = release("v1.0.0");
	hostile["body"] = json!("## Fixed\n\n- A [link](javascript:alert(1)) and **bold**\n\n<script>alert(1)</script><img src=x onerror=alert(1)>");
	let server = serving(json!([hostile])).await;
	let snapshot = feed(&server, "1.0.0").refresh(Duration::ZERO).await.unwrap();
	let html = &snapshot.releases[0].html;

	assert!(html.contains("<h2>Fixed</h2>"));
	assert!(html.contains("<strong>bold</strong>"));
	assert!(!html.contains("<script"));
	assert!(!html.contains("javascript:"));
	assert!(!html.contains("onerror"));
}

#[tokio::test]
async fn a_heading_that_repeats_the_version_is_dropped() {
	let mut titled = release("v1.2.0");
	titled["body"] = json!("\r\n## [1.2.0] - 2026-12-01\r\n\r\n### Added\r\n\r\n- Kept");
	let mut other = release("v1.1.0");
	other["body"] = json!("## Highlights\n\nKept too");
	let server = serving(json!([titled, other])).await;
	let snapshot = feed(&server, "1.0.0").refresh(Duration::ZERO).await.unwrap();

	assert!(!snapshot.releases[0].html.contains("1.2.0"));
	assert!(snapshot.releases[0].html.starts_with("<h3>Added</h3>"));
	assert!(snapshot.releases[1].html.contains("<h2>Highlights</h2>"));
}

#[tokio::test]
async fn a_failed_check_keeps_the_last_good_list() {
	let server = MockServer::start().await;
	Mock::given(method("GET"))
		.and(path(RELEASES_PATH))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!([release("v1.1.0")])))
		.up_to_n_times(1)
		.mount(&server)
		.await;
	Mock::given(method("GET")).and(path(RELEASES_PATH)).respond_with(ResponseTemplate::new(500)).expect(1).mount(&server).await;
	let feed = feed(&server, "1.0.0");
	feed.current(Duration::ZERO).await.unwrap();

	let after_failure = feed.current(Duration::ZERO).await.unwrap();
	let while_waiting = feed.current(Duration::ZERO).await.unwrap();

	assert_eq!(after_failure.latest().unwrap().version, "1.1.0");
	assert_eq!(while_waiting.checked_at, after_failure.checked_at);
}

#[tokio::test]
async fn an_unreachable_source_is_an_error_and_is_not_asked_again_at_once() {
	let server = MockServer::start().await;
	Mock::given(method("GET")).and(path(RELEASES_PATH)).respond_with(ResponseTemplate::new(503)).expect(1).mount(&server).await;
	let feed = feed(&server, "1.0.0");

	assert!(feed.current(Duration::ZERO).await.is_err());
	assert!(feed.current(Duration::ZERO).await.is_err());
	assert!(feed.snapshot().is_none());
}

#[tokio::test]
async fn pages_follow_the_version_given() {
	let server = serving(json!([release("v1.3.0"), release("v1.2.0"), release("v1.1.0"), release("v1.0.0")])).await;
	let snapshot = feed(&server, "1.0.0").refresh(Duration::ZERO).await.unwrap();
	let listed = |before: Option<&str>, limit| {
		let before = before.and_then(parse_version);
		let page = page(&snapshot.releases, before.as_ref(), limit);
		(page.releases.iter().map(|release| release.version.as_str()).collect::<Vec<_>>(), page.has_more)
	};

	assert_eq!(listed(None, 3), (vec!["1.3.0", "1.2.0", "1.1.0"], true));
	assert_eq!(listed(Some("1.1.0"), 3), (vec!["1.0.0"], false));
	assert_eq!(listed(Some("v1.2.5"), 1), (vec!["1.2.0"], true));
	assert_eq!(listed(Some("1.0.0"), 3), (vec![], false));
	assert_eq!(listed(None, 0), (vec!["1.3.0"], true));
}

#[tokio::test]
async fn administrators_are_told_once_for_each_new_version() {
	let server = serving(json!([release("v1.1.0"), release("v1.0.0")])).await;
	let snapshot = feed(&server, "1.0.0").refresh(Duration::ZERO).await.unwrap();

	let first = notice(&snapshot, Method::Install, None).expect("a new version");
	assert_eq!(first.version, "1.1.0");
	assert_eq!(first.title, "Obsidian 1.1.0 is available");
	assert!(notice(&snapshot, Method::Docker, Some("1.0.5")).is_some());
	assert_eq!(notice(&snapshot, Method::Install, Some("1.1.0")), None);
	assert_eq!(notice(&snapshot, Method::Managed, None), None);

	let current = feed(&server, "1.1.0").refresh(Duration::ZERO).await.unwrap();
	assert_eq!(notice(&current, Method::Install, None), None);
}
