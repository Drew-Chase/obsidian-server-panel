use md5::Md5;
use obsidian_common::{CommonError, Result};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::http::get_text_optional;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
	Sha256,
	Sha1,
	Md5,
}

impl Algorithm {
	fn name(self) -> &'static str {
		match self {
			Self::Sha256 => "sha256",
			Self::Sha1 => "sha1",
			Self::Md5 => "md5",
		}
	}

	fn hex_len(self) -> usize {
		match self {
			Self::Sha256 => 64,
			Self::Sha1 => 40,
			Self::Md5 => 32,
		}
	}

	fn from_name(name: &str) -> Option<Self> {
		[Self::Sha256, Self::Sha1, Self::Md5].into_iter().find(|algorithm| algorithm.name().eq_ignore_ascii_case(name))
	}
}

/// A digest an upstream published for a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checksum {
	algorithm: Algorithm,
	digest: String,
}

impl Checksum {
	/// Accepts a bare digest or the `<digest>  <file name>` line that `sha256sum` and Maven repositories write.
	pub fn new(algorithm: Algorithm, published: &str) -> Result<Self> {
		let digest = published.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
		if digest.len() != algorithm.hex_len() || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
			return Err(CommonError::Other(format!("the published {} checksum is malformed", algorithm.name())));
		}
		Ok(Self { algorithm, digest })
	}

	/// Reads the `sha256:<digest>` form that GitHub reports for release assets.
	pub fn parse_prefixed(value: &str) -> Result<Self> {
		let (name, digest) = value
			.split_once(':')
			.ok_or_else(|| CommonError::Other("the published checksum names no algorithm".into()))?;
		let algorithm = Algorithm::from_name(name)
			.ok_or_else(|| CommonError::Other(format!("the published checksum uses an unsupported algorithm '{name}'")))?;
		Self::new(algorithm, digest)
	}

	/// Reads the base64 MD5 a server sends in its `Content-MD5` header, which minecraft.net does for Bedrock archives.
	pub fn from_content_md5(header: &str) -> Option<Self> {
		use base64::Engine;
		let bytes = base64::engine::general_purpose::STANDARD.decode(header.trim()).ok()?;
		Self::new(Algorithm::Md5, &hex::encode(bytes)).ok()
	}

	pub fn algorithm(&self) -> Algorithm {
		self.algorithm
	}

	pub fn digest(&self) -> &str {
		&self.digest
	}

	pub(crate) fn hasher(&self) -> Hasher {
		match self.algorithm {
			Algorithm::Sha256 => Hasher::Sha256(Sha256::new()),
			Algorithm::Sha1 => Hasher::Sha1(Sha1::new()),
			Algorithm::Md5 => Hasher::Md5(Md5::new()),
		}
	}

	pub(crate) fn verify(&self, hasher: Hasher) -> Result<()> {
		let actual = hasher.finish();
		if actual == self.digest {
			return Ok(());
		}
		Err(CommonError::Other(format!(
			"the download does not match its published {} checksum (expected {}, got {actual}) and was discarded",
			self.algorithm.name(),
			self.digest
		)))
	}
}

pub(crate) enum Hasher {
	Sha256(Sha256),
	Sha1(Sha1),
	Md5(Md5),
}

impl Hasher {
	pub(crate) fn update(&mut self, bytes: &[u8]) {
		match self {
			Self::Sha256(hasher) => hasher.update(bytes),
			Self::Sha1(hasher) => hasher.update(bytes),
			Self::Md5(hasher) => hasher.update(bytes),
		}
	}

	fn finish(self) -> String {
		match self {
			Self::Sha256(hasher) => hex::encode(hasher.finalize()),
			Self::Sha1(hasher) => hex::encode(hasher.finalize()),
			Self::Md5(hasher) => hex::encode(hasher.finalize()),
		}
	}
}

/// Maven repositories publish `<file>.sha256` and `<file>.sha1` beside every artifact. Nothing published means nothing to verify against.
pub(crate) async fn maven_sidecar(artifact_url: &str) -> Result<Option<Checksum>> {
	for algorithm in [Algorithm::Sha256, Algorithm::Sha1, Algorithm::Md5] {
		let Some(text) = get_text_optional(&format!("{artifact_url}.{}", algorithm.name())).await? else { continue };
		match Checksum::new(algorithm, &text) {
			Ok(checksum) => return Ok(Some(checksum)),
			Err(error) => tracing::warn!(%error, url = artifact_url, "ignoring an unreadable checksum file"),
		}
	}
	tracing::warn!(url = artifact_url, "no checksum is published for this download, so it is not verified");
	Ok(None)
}

#[cfg(test)]
mod tests {
	use super::*;

	const HELLO_SHA256: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
	const HELLO_SHA1: &str = "aaf4c61ddcc5e8a2dabede0f3b482cd9aea9434d";
	const HELLO_MD5: &str = "5d41402abc4b2a76b9719d911017c592";

	fn check(checksum: &Checksum, bytes: &[u8]) -> Result<()> {
		let mut hasher = checksum.hasher();
		hasher.update(bytes);
		checksum.verify(hasher)
	}

	#[test]
	fn every_algorithm_accepts_the_matching_bytes() {
		for (algorithm, digest) in [(Algorithm::Sha256, HELLO_SHA256), (Algorithm::Sha1, HELLO_SHA1), (Algorithm::Md5, HELLO_MD5)] {
			assert!(check(&Checksum::new(algorithm, digest).unwrap(), b"hello").is_ok());
		}
	}

	#[test]
	fn other_bytes_are_rejected_with_both_digests_named() {
		let checksum = Checksum::new(Algorithm::Sha256, HELLO_SHA256).unwrap();
		let message = check(&checksum, b"tampered").unwrap_err().to_string();
		assert!(message.contains("sha256") && message.contains(HELLO_SHA256) && message.contains("discarded"));
	}

	#[test]
	fn a_published_file_line_and_upper_case_are_normalised() {
		let line = format!("{}  forge-installer.jar\n", HELLO_SHA256.to_ascii_uppercase());
		assert_eq!(Checksum::new(Algorithm::Sha256, &line).unwrap().digest(), HELLO_SHA256);
	}

	#[test]
	fn malformed_digests_are_refused() {
		assert!(Checksum::new(Algorithm::Sha256, "").is_err());
		assert!(Checksum::new(Algorithm::Sha256, HELLO_SHA1).is_err());
		assert!(Checksum::new(Algorithm::Sha1, &"z".repeat(40)).is_err());
	}

	#[test]
	fn a_content_md5_header_is_a_checksum() {
		assert_eq!(Checksum::from_content_md5("XUFAKrxLKna5cZ2REBfFkg==").unwrap().digest(), HELLO_MD5);
		assert!(Checksum::from_content_md5("not base64!").is_none());
		assert!(Checksum::from_content_md5("aGVsbG8=").is_none());
	}

	#[test]
	fn github_digests_carry_their_algorithm() {
		let checksum = Checksum::parse_prefixed(&format!("sha256:{HELLO_SHA256}")).unwrap();
		assert_eq!(checksum.algorithm(), Algorithm::Sha256);
		assert!(Checksum::parse_prefixed(HELLO_SHA256).is_err());
		assert!(Checksum::parse_prefixed("sha3:abcd").is_err());
	}
}
