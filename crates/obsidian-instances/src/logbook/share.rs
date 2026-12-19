use std::collections::VecDeque;
use std::path::Path;
use std::sync::LazyLock;

use obsidian_common::Result;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::reader::LineReader;
use super::redact::{RedactionCounts, redact_line};

const UPLOAD_URL: &str = "https://api.mclo.gs/1/log";
const MAX_SHARE_LINES: usize = 25_000;
const MAX_SHARE_BYTES: usize = 9 * 1024 * 1024;
const SAMPLE_LINES: usize = 12;
const PLACEHOLDERS: [&str; 4] = ["<ip>", "<email>", "<redacted>", "<user>"];
const USER_AGENT: &str = concat!("Obsidian/", env!("CARGO_PKG_VERSION"));

static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| obsidian_loaders::http_client(USER_AGENT));

#[derive(Debug)]
pub struct PreparedShare {
	pub text: String,
	pub lines: usize,
	pub bytes: usize,
	/// Lines left out at the start because mclo.gs accepts at most 25,000 lines and 10 MiB.
	pub dropped_lines: usize,
	pub redactions: RedactionCounts,
	/// Redacted lines that show what was replaced.
	pub samples: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SharePreview {
	pub lines: usize,
	pub bytes: usize,
	pub dropped_lines: usize,
	pub redactions: RedactionCounts,
	pub samples: Vec<String>,
	/// The service the log is uploaded to.
	pub service: &'static str,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SharedLog {
	pub id: String,
	pub url: String,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ShareError(pub String);

#[derive(Deserialize)]
struct UploadResponse {
	success: bool,
	id: Option<String>,
	url: Option<String>,
	error: Option<String>,
}

impl PreparedShare {
	pub fn preview(&self) -> SharePreview {
		SharePreview {
			lines: self.lines,
			bytes: self.bytes,
			dropped_lines: self.dropped_lines,
			redactions: self.redactions,
			samples: self.samples.clone(),
			service: "mclo.gs",
		}
	}
}

pub fn prepare(path: &Path) -> Result<PreparedShare> {
	let mut reader = LineReader::open(path)?;
	let mut kept: VecDeque<String> = VecDeque::new();
	let mut kept_bytes = 0usize;
	let mut total = 0usize;
	while let Some((_, line)) = reader.next_line() {
		total += 1;
		kept_bytes += line.len() + 1;
		kept.push_back(line);
		while kept.len() > MAX_SHARE_LINES || kept_bytes > MAX_SHARE_BYTES {
			let Some(front) = kept.pop_front() else { break };
			kept_bytes -= front.len() + 1;
		}
	}
	let dropped_lines = total - kept.len();
	let mut redactions = RedactionCounts::default();
	let mut samples = Vec::new();
	let mut text = String::with_capacity(kept_bytes);
	for line in &kept {
		let redacted = redact_line(line, &mut redactions);
		if samples.len() < SAMPLE_LINES && PLACEHOLDERS.iter().any(|placeholder| redacted.contains(placeholder)) {
			samples.push(redacted.chars().take(300).collect());
		}
		text.push_str(&redacted);
		text.push('\n');
	}
	Ok(PreparedShare { lines: kept.len(), bytes: text.len(), text, dropped_lines, redactions, samples })
}

pub async fn upload(text: String) -> std::result::Result<SharedLog, ShareError> {
	let response = CLIENT
		.post(UPLOAD_URL)
		.form(&[("content", text)])
		.send()
		.await
		.map_err(|error| ShareError(format!("could not reach mclo.gs: {error}")))?;
	let status = response.status();
	let body: UploadResponse = response
		.json()
		.await
		.map_err(|_| ShareError(format!("mclo.gs answered with an unexpected response ({status})")))?;
	match body {
		UploadResponse { success: true, id: Some(id), url: Some(url), .. } if url.starts_with("https://") => Ok(SharedLog { id, url }),
		UploadResponse { error, .. } => Err(ShareError(format!("mclo.gs refused the log: {}", error.unwrap_or_else(|| status.to_string())))),
	}
}

#[cfg(test)]
mod tests {
	use super::prepare;

	#[test]
	fn redacts_and_keeps_only_the_tail_that_fits() {
		let dir = tempfile::tempdir().unwrap();
		let path = dir.path().join("latest.log");
		let mut text = String::new();
		for index in 0..25_010 {
			text.push_str(&format!("line {index}\n"));
		}
		text.push_str("Steve[/203.0.113.7:555] logged in\nrcon.password=hunter2\n");
		std::fs::write(&path, text).unwrap();
		let prepared = prepare(&path).unwrap();
		assert_eq!(prepared.lines, 25_000);
		assert_eq!(prepared.dropped_lines, 12);
		assert!(prepared.text.ends_with("Steve[/<ip>:555] logged in\nrcon.password=<redacted>\n"));
		assert!(!prepared.text.contains("hunter2") && !prepared.text.contains("203.0.113.7"));
		assert_eq!(prepared.redactions.total(), 2);
		assert_eq!(prepared.samples.len(), 2);
	}
}
