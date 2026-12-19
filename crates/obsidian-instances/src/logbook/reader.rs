use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use flate2::read::MultiGzDecoder;
use obsidian_common::Result;

const MAX_LINE_BYTES: u64 = 16 * 1024;

pub(super) struct LineReader {
	inner: Box<dyn BufRead + Send>,
	buffer: Vec<u8>,
	number: u32,
	read: u64,
}

impl LineReader {
	pub(super) fn open(path: &Path) -> Result<Self> {
		let file = File::open(path)?;
		let compressed = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("gz"));
		let source: Box<dyn Read + Send> = if compressed { Box::new(MultiGzDecoder::new(file)) } else { Box::new(file) };
		Ok(Self { inner: Box::new(BufReader::with_capacity(64 * 1024, source)), buffer: Vec::new(), number: 0, read: 0 })
	}

	pub(super) fn bytes_read(&self) -> u64 {
		self.read
	}

	/// Returns the next line without its terminator, cut at `MAX_LINE_BYTES`, and its one-based number.
	pub(super) fn next_line(&mut self) -> Option<(u32, String)> {
		self.buffer.clear();
		let mut chunk = self.inner.by_ref().take(MAX_LINE_BYTES);
		let read = chunk.read_until(b'\n', &mut self.buffer).ok()?;
		if read == 0 {
			return None;
		}
		self.read += read as u64;
		if self.buffer.last() != Some(&b'\n') && read as u64 == MAX_LINE_BYTES {
			let mut skipped = Vec::new();
			if let Ok(extra) = self.inner.read_until(b'\n', &mut skipped) {
				self.read += extra as u64;
			}
		}
		self.number += 1;
		while matches!(self.buffer.last(), Some(b'\n' | b'\r')) {
			self.buffer.pop();
		}
		Some((self.number, String::from_utf8_lossy(&self.buffer).into_owned()))
	}
}

impl Iterator for LineReader {
	type Item = (u32, String);

	fn next(&mut self) -> Option<Self::Item> {
		self.next_line()
	}
}
