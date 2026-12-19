use std::fmt::Display;
use std::path::{Path, PathBuf};

use obsidian_common::disk::SpaceBudget;
use obsidian_common::{CommonError, Result, Unfinished};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;
use sha1::{Digest, Sha1};
use sha2::Sha256;
use tokio::io::AsyncWriteExt;

const USER_AGENT: &str = concat!(
	"Obsidian/",
	env!("CARGO_PKG_VERSION"),
	" (+https://github.com/Drew-Chase/obsidian-server-panel)"
);

pub fn client() -> reqwest::Client {
	obsidian_loaders::http_client(USER_AGENT)
}

pub fn upstream(error: impl Display) -> CommonError {
	CommonError::Other(format!("content provider request failed: {error}"))
}

pub fn segment(value: &str) -> Result<&str> {
	let valid = !matches!(value, "" | "." | "..")
		&& value.len() <= 128
		&& value
			.bytes()
			.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
	if valid {
		Ok(value)
	} else {
		Err(CommonError::Invalid(format!("invalid project identifier '{value}'")))
	}
}

pub async fn json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
	serde_json::from_slice(&bytes(request).await?).map_err(upstream)
}

pub async fn bytes(request: RequestBuilder) -> Result<Vec<u8>> {
	let (client, request) = request.build_split();
	let request = request.map_err(upstream)?;
	let attempt = || {
		let request = request.try_clone().expect("provider requests have no streaming body");
		let client = &client;
		async move { client.execute(request).await?.error_for_status()?.bytes().await }
	};
	obsidian_loaders::with_retries(attempt).await.map(Vec::from).map_err(provider_error)
}

fn provider_error(error: reqwest::Error) -> CommonError {
	match error.status() {
		Some(StatusCode::NOT_FOUND) => CommonError::NotFound("content not found on provider".into()),
		Some(status) => upstream(format!("HTTP {status}")),
		None => upstream(error),
	}
}

pub async fn download(client: &reqwest::Client, url: &str) -> Result<Vec<u8>> {
	bytes(client.get(url)).await
}

pub fn endpoint(base: &str, segments: &[&str]) -> Result<Url> {
	if let Some(bad) = segments.iter().find(|part| matches!(part.trim(), "" | "." | "..")) {
		return Err(CommonError::Invalid(format!("invalid path segment '{bad}'")));
	}
	let mut url = Url::parse(base).map_err(upstream)?;
	url.path_segments_mut()
		.map_err(|()| upstream("endpoint base cannot carry path segments"))?
		.extend(segments);
	Ok(url)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Checksums<'a> {
	pub sha1: Option<&'a str>,
	pub sha256: Option<&'a str>,
}

pub fn checksum_failed() -> CommonError {
	CommonError::Other("downloaded file failed checksum verification".into())
}

/// Streams `url` to `dest` through a hidden part file beside it, so memory use stays flat however large
/// the file is. The part is checked against free space and the checksums before it takes the real name.
pub async fn download_to(client: &reqwest::Client, url: &str, dest: &Path, checksums: Checksums<'_>) -> Result<u64> {
	let parent = dest.parent().ok_or_else(|| CommonError::Invalid(format!("no folder for {}", dest.display())))?;
	tokio::fs::create_dir_all(parent).await?;
	let partial = Unfinished::new(partial_path(dest));
	let attempt = || async { transfer(client.get(url).send().await?.error_for_status()?, partial.path(), checksums).await };
	let size = obsidian_loaders::with_retries(attempt).await.map_err(provider_error)??;
	partial.commit(dest).await?;
	Ok(size)
}

fn partial_path(dest: &Path) -> PathBuf {
	let mut name = std::ffi::OsString::from(".");
	name.push(dest.file_name().unwrap_or_default());
	name.push(format!(".{}.part", hex::encode(rand::random::<[u8; 6]>())));
	dest.with_file_name(name)
}

/// The outer error is the connection's and worth another try. The inner one is the disk's or the
/// checksum's and is not.
async fn transfer(mut response: reqwest::Response, partial: &Path, checksums: Checksums<'_>) -> reqwest::Result<Result<u64>> {
	let mut file = match tokio::fs::File::create(partial).await {
		Ok(file) => file,
		Err(error) => return Ok(Err(error.into())),
	};
	let budget = match SpaceBudget::new(partial) {
		Ok(budget) => budget,
		Err(error) => return Ok(Err(error)),
	};
	if let Err(error) = budget.check(response.content_length().unwrap_or(0)) {
		return Ok(Err(error));
	}
	let mut sha1 = checksums.sha1.map(|_| Sha1::new());
	let mut sha256 = checksums.sha256.map(|_| Sha256::new());
	let mut size = 0u64;
	while let Some(chunk) = response.chunk().await? {
		size += chunk.len() as u64;
		if let Err(error) = budget.check(size) {
			return Ok(Err(error));
		}
		if let Some(hasher) = &mut sha1 {
			hasher.update(&chunk);
		}
		if let Some(hasher) = &mut sha256 {
			hasher.update(&chunk);
		}
		if let Err(error) = file.write_all(&chunk).await {
			return Ok(Err(error.into()));
		}
	}
	if let Err(error) = file.flush().await {
		return Ok(Err(error.into()));
	}
	let matches = |actual: Option<Vec<u8>>, expected: Option<&str>| match (actual, expected) {
		(Some(actual), Some(expected)) => hex::encode(actual).eq_ignore_ascii_case(expected),
		_ => true,
	};
	let valid = matches(sha1.map(|hasher| hasher.finalize().to_vec()), checksums.sha1)
		&& matches(sha256.map(|hasher| hasher.finalize().to_vec()), checksums.sha256);
	Ok(if valid { Ok(size) } else { Err(checksum_failed()) })
}

#[cfg(test)]
mod tests {
	use tokio::io::AsyncReadExt;
	use tokio::net::TcpListener;

	use super::*;

	const BODY: &[u8] = b"abc";
	const SHA1_OF_BODY: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

	async fn serve(body: &'static [u8]) -> String {
		let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
		let address = listener.local_addr().unwrap();
		tokio::spawn(async move {
			while let Ok((mut socket, _)) = listener.accept().await {
				let mut request = [0u8; 1024];
				let _ = socket.read(&mut request).await;
				let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
				let _ = socket.write_all(head.as_bytes()).await;
				let _ = socket.write_all(body).await;
			}
		});
		format!("http://{address}/file.jar")
	}

	#[tokio::test]
	async fn streams_a_verified_download_into_place() {
		let url = serve(BODY).await;
		let dir = tempfile::tempdir().unwrap();
		let dest = dir.path().join("mods/file.jar");
		let checksums = Checksums { sha1: Some(SHA1_OF_BODY), sha256: None };

		assert_eq!(download_to(&client(), &url, &dest, checksums).await.unwrap(), 3);

		assert_eq!(std::fs::read(&dest).unwrap(), BODY);
		assert_eq!(std::fs::read_dir(dir.path().join("mods")).unwrap().count(), 1);
	}

	#[tokio::test]
	async fn a_checksum_mismatch_leaves_nothing_behind() {
		let url = serve(b"abd").await;
		let dir = tempfile::tempdir().unwrap();
		let dest = dir.path().join("file.jar");
		let checksums = Checksums { sha1: Some(SHA1_OF_BODY), sha256: None };

		assert!(download_to(&client(), &url, &dest, checksums).await.is_err());

		assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
	}
}
