use std::fmt::Display;

use obsidian_common::{CommonError, Result};
use reqwest::{RequestBuilder, StatusCode, Url};
use serde::de::DeserializeOwned;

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
	obsidian_loaders::with_retries(attempt).await.map(Vec::from).map_err(|error| match error.status() {
		Some(StatusCode::NOT_FOUND) => CommonError::NotFound("content not found on provider".into()),
		Some(status) => upstream(format!("HTTP {status}")),
		None => upstream(error),
	})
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
