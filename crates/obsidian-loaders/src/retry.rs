use std::fmt::Display;
use std::future::Future;
use std::pin::pin;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use obsidian_common::Result;
use reqwest::StatusCode;
use tokio::sync::mpsc::{self, Receiver, Sender};

use crate::upstream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a connection may stay silent before the request counts as stalled.
const STALL_TIMEOUT: Duration = Duration::from_secs(60);
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(45);
const RETRIES: usize = 3;
const PROGRESS_BUFFER: usize = 32;

/// There is no limit on the whole transfer, because a large file on a slow line is not a failure.
pub fn http_client(user_agent: &str) -> reqwest::Client {
	reqwest::Client::builder()
		.user_agent(user_agent)
		.connect_timeout(CONNECT_TIMEOUT)
		.read_timeout(STALL_TIMEOUT)
		.build()
		.expect("static http client configuration is valid")
}

fn policy() -> ExponentialBuilder {
	ExponentialBuilder::default().with_min_delay(Duration::from_secs(1)).with_max_times(RETRIES).with_jitter()
}

fn is_transient(error: &reqwest::Error) -> bool {
	match error.status() {
		Some(status) => status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS,
		None => !error.is_builder() && !error.is_decode(),
	}
}

/// Repeats a request that failed for a reason that may pass, such as a timeout or a busy server.
pub async fn with_retries<T, F>(attempt: impl FnMut() -> F) -> std::result::Result<T, reqwest::Error>
where
	F: Future<Output = std::result::Result<T, reqwest::Error>>,
{
	attempt.retry(policy()).when(is_transient).await
}

/// piston-mc sets no timeouts of its own.
pub async fn lookup<T, E: Display, F>(mut attempt: impl FnMut() -> F) -> Result<T>
where
	F: Future<Output = std::result::Result<T, E>>,
{
	let limited = || {
		let request = tokio::time::timeout(LOOKUP_TIMEOUT, attempt());
		async move {
			match request.await {
				Ok(outcome) => outcome.map_err(upstream),
				Err(_) => Err(upstream("the server did not answer in time")),
			}
		}
	};
	limited.retry(policy()).await
}

/// Runs a piston-mc download and tries again when it fails or reports no progress for a minute.
pub async fn piston_download<U, E: Display, F>(mut start: impl FnMut(Sender<U>) -> F, mut on_progress: impl FnMut(U)) -> Result<()>
where
	F: Future<Output = std::result::Result<(), E>>,
{
	let mut left = RETRIES;
	loop {
		let (sender, progress) = mpsc::channel(PROGRESS_BUFFER);
		match watch(start(sender), progress, STALL_TIMEOUT, &mut on_progress).await {
			Ok(()) => return Ok(()),
			Err(error) if left == 0 => return Err(error),
			Err(error) => {
				tracing::warn!(%error, "download failed, trying again");
				left -= 1;
				tokio::time::sleep(Duration::from_secs(1 << (RETRIES - left))).await;
			}
		}
	}
}

async fn watch<U, E: Display>(
	download: impl Future<Output = std::result::Result<(), E>>,
	mut progress: Receiver<U>,
	stall: Duration,
	on_progress: &mut impl FnMut(U),
) -> Result<()> {
	let mut download = pin!(download);
	loop {
		tokio::select! {
			outcome = &mut download => return outcome.map_err(upstream),
			Some(update) = progress.recv() => on_progress(update),
			() = tokio::time::sleep(stall) => return Err(upstream("the download stalled")),
		}
	}
}

#[cfg(test)]
mod tests {
	use std::convert::Infallible;
	use std::future::pending;

	use super::*;

	#[tokio::test]
	async fn a_silent_download_counts_as_stalled() {
		let (sender, progress) = mpsc::channel(4);
		let mut seen = 0;
		let download = async {
			for step in 0..3 {
				sender.send(step).await.unwrap();
				tokio::time::sleep(Duration::from_millis(30)).await;
			}
			pending::<std::result::Result<(), Infallible>>().await
		};
		let outcome = watch(download, progress, Duration::from_millis(80), &mut |_| seen += 1).await;
		assert!(outcome.unwrap_err().to_string().contains("stalled"));
		assert_eq!(seen, 3);
	}
}
