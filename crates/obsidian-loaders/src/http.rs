use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use obsidian_common::{Result, Unfinished};
use serde::de::DeserializeOwned;
use tokio::io::AsyncWriteExt;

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

async fn get(url: &str) -> reqwest::Result<reqwest::Response> {
	CLIENT.get(url).send().await?.error_for_status()
}

pub(crate) async fn download(url: &str, destination: &Path, stage: Stage<'_>, label: &str) -> Result<()> {
	fetch_file(url, destination, |fraction| stage.report(fraction, label)).await
}

pub async fn fetch_file(url: &str, destination: &Path, on_progress: impl Fn(f32)) -> Result<()> {
	if let Some(parent) = destination.parent() {
		tokio::fs::create_dir_all(parent).await?;
	}
	let partial = Unfinished::new(partial_path(destination));
	with_retries(|| async { transfer(get(url).await?, partial.path(), &on_progress).await }).await.map_err(upstream)??;
	Ok(partial.commit(destination).await?)
}

fn partial_path(destination: &Path) -> PathBuf {
	let id = PARTIAL_ID.fetch_add(1, Ordering::Relaxed);
	let mut name = destination.file_name().unwrap_or_default().to_os_string();
	name.push(format!(".{}-{id}.part", std::process::id()));
	destination.with_file_name(name)
}

/// The outer error is the connection's and worth another try. The inner one is the disk's and is not.
async fn transfer(mut response: reqwest::Response, partial: &Path, on_progress: &impl Fn(f32)) -> reqwest::Result<Result<()>> {
	let total = response.content_length().filter(|total| *total > 0);
	let mut file = match tokio::fs::File::create(partial).await {
		Ok(file) => file,
		Err(error) => return Ok(Err(error.into())),
	};
	let mut received = 0u64;
	let mut reported = 0.0f32;
	while let Some(chunk) = response.chunk().await? {
		if let Err(error) = file.write_all(&chunk).await {
			return Ok(Err(error.into()));
		}
		received += chunk.len() as u64;
		if let Some(total) = total {
			let fraction = received as f32 / total as f32;
			if fraction - reported >= REPORT_STEP {
				reported = fraction;
				on_progress(fraction);
			}
		}
	}
	Ok(file.flush().await.map_err(Into::into))
}
