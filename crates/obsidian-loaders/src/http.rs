use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use obsidian_common::{Result, SpaceGuard, Unfinished, ensure_room};
use serde::de::DeserializeOwned;
use tokio::io::AsyncWriteExt;

use crate::checksum::Checksum;
use crate::progress::Stage;
use crate::retry::{http_client, with_retries};
use crate::upstream;

const USER_AGENT: &str = "Obsidian-Panel";
const REPORT_STEP: f32 = 0.01;

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| http_client(USER_AGENT));
static PARTIAL_ID: AtomicU64 = AtomicU64::new(0);

pub async fn get_json<T: DeserializeOwned>(url: &str) -> Result<T> {
	with_retries(|| async { get(url).await?.json().await }).await.map_err(upstream)
}

pub async fn get_text(url: &str) -> Result<String> {
	with_retries(|| async { get(url).await?.text().await }).await.map_err(upstream)
}

pub(crate) async fn get_text_optional(url: &str) -> Result<Option<String>> {
	match with_retries(|| async { get(url).await?.text().await }).await {
		Ok(text) => Ok(Some(text)),
		Err(error) if error.status() == Some(reqwest::StatusCode::NOT_FOUND) => Ok(None),
		Err(error) => Err(upstream(error)),
	}
}

async fn get(url: &str) -> reqwest::Result<reqwest::Response> {
	CLIENT.get(url).send().await?.error_for_status()
}

pub(crate) async fn download(url: &str, destination: &Path, stage: Stage<'_>, label: &str) -> Result<()> {
	download_verified(url, destination, None, stage, label).await
}

/// The file is moved into place only after it matches the checksum, so a cached file is always a verified one.
pub(crate) async fn download_verified(
	url: &str,
	destination: &Path,
	checksum: Option<&Checksum>,
	stage: Stage<'_>,
	label: &str,
) -> Result<()> {
	fetch_verified(url, destination, checksum, |fraction| stage.report(fraction, label)).await
}

pub async fn fetch_file(url: &str, destination: &Path, on_progress: impl Fn(f32)) -> Result<()> {
	fetch_verified(url, destination, None, on_progress).await
}

pub async fn fetch_verified(url: &str, destination: &Path, checksum: Option<&Checksum>, on_progress: impl Fn(f32)) -> Result<()> {
	if let Some(parent) = destination.parent() {
		tokio::fs::create_dir_all(parent).await?;
	}
	let partial = Unfinished::new(partial_path(destination));
	with_retries(|| async { transfer(get(url).await?, partial.path(), checksum, &on_progress).await })
		.await
		.map_err(upstream)??;
	Ok(partial.commit(destination).await?)
}

/// A server that sends `Content-MD5` lets a download with no published checksum be verified anyway.
fn content_md5(response: &reqwest::Response) -> Option<Checksum> {
	response.headers().get("content-md5")?.to_str().ok().and_then(Checksum::from_content_md5)
}

fn partial_path(destination: &Path) -> PathBuf {
	let id = PARTIAL_ID.fetch_add(1, Ordering::Relaxed);
	let mut name = destination.file_name().unwrap_or_default().to_os_string();
	name.push(format!(".{}-{id}.part", std::process::id()));
	destination.with_file_name(name)
}

/// The outer error is the connection's and worth another try. The inner one is the disk's or a failed checksum, and is not.
async fn transfer(
	mut response: reqwest::Response,
	partial: &Path,
	checksum: Option<&Checksum>,
	on_progress: &impl Fn(f32),
) -> reqwest::Result<Result<()>> {
	let announced = checksum.is_none().then(|| content_md5(&response)).flatten();
	let checksum = checksum.or(announced.as_ref());
	let total = response.content_length().filter(|total| *total > 0);
	let folder = partial.parent().unwrap_or(partial);
	if let Some(total) = total
		&& let Err(error) = ensure_room(folder, total, "this download")
	{
		return Ok(Err(error));
	}
	let guard = SpaceGuard::new(folder, "downloading");
	let mut file = match tokio::fs::File::create(partial).await {
		Ok(file) => file,
		Err(error) => return Ok(Err(error.into())),
	};
	let mut hasher = checksum.map(Checksum::hasher);
	let mut received = 0u64;
	let mut reported = 0.0f32;
	while let Some(chunk) = response.chunk().await? {
		if let Err(error) = file.write_all(&chunk).await {
			return Ok(Err(error.into()));
		}
		if let Some(hasher) = &mut hasher {
			hasher.update(&chunk);
		}
		received += chunk.len() as u64;
		if let Err(error) = guard.wrote(chunk.len() as u64) {
			return Ok(Err(error));
		}
		if let Some(total) = total {
			let fraction = received as f32 / total as f32;
			if fraction - reported >= REPORT_STEP {
				reported = fraction;
				on_progress(fraction);
			}
		}
	}
	if let Err(error) = file.flush().await {
		return Ok(Err(error.into()));
	}
	Ok(match (checksum, hasher) {
		(Some(checksum), Some(hasher)) => checksum.verify(hasher),
		_ => Ok(()),
	})
}

#[cfg(test)]
mod tests {
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::TcpListener;

	use super::*;
	use crate::checksum::Algorithm;

	const BODY: &[u8] = b"hello";
	const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

	async fn serve_once() -> String {
		serve_with("").await
	}

	async fn serve_with(extra_header: &'static str) -> String {
		let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
		let url = format!("http://{}/file.jar", listener.local_addr().unwrap());
		tokio::spawn(async move {
			let (mut socket, _) = listener.accept().await.unwrap();
			let mut request = [0u8; 1024];
			let _ = socket.read(&mut request).await.unwrap();
			let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{extra_header}Connection: close\r\n\r\n", BODY.len());
			socket.write_all(head.as_bytes()).await.unwrap();
			socket.write_all(BODY).await.unwrap();
		});
		url
	}

	#[tokio::test]
	async fn a_matching_download_is_kept() {
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("server.jar");
		let checksum = Checksum::new(Algorithm::Sha256, HELLO_SHA256).unwrap();
		fetch_verified(&serve_once().await, &target, Some(&checksum), |_| {}).await.unwrap();
		assert_eq!(tokio::fs::read(&target).await.unwrap(), BODY);
	}

	#[tokio::test]
	async fn a_mismatched_download_is_discarded_and_never_cached() {
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("server.jar");
		let checksum = Checksum::new(Algorithm::Sha256, &"0".repeat(64)).unwrap();
		let error = fetch_verified(&serve_once().await, &target, Some(&checksum), |_| {}).await.unwrap_err();
		assert!(error.to_string().contains("does not match"));
		assert!(!target.exists());
		assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
	}

	#[tokio::test]
	async fn a_content_md5_header_verifies_a_download_without_a_published_checksum() {
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("server.zip");
		fetch_file(&serve_with("Content-MD5: XUFAKrxLKna5cZ2REBfFkg==\r\n").await, &target, |_| {}).await.unwrap();
		assert!(target.exists());
		let error = fetch_file(&serve_with("Content-MD5: AAAAAAAAAAAAAAAAAAAAAA==\r\n").await, &target, |_| {}).await.unwrap_err();
		assert!(error.to_string().contains("md5"));
	}

	#[tokio::test]
	async fn a_download_without_a_published_checksum_is_still_accepted() {
		let dir = tempfile::tempdir().unwrap();
		let target = dir.path().join("server.jar");
		fetch_verified(&serve_once().await, &target, None, |_| {}).await.unwrap();
		assert!(target.exists());
	}
}
