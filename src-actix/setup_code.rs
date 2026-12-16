//! Proof that whoever finishes the setup wizard can read this machine's log, files or environment.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use obsidian_auth::hash_token;
use obsidian_common::{CommonError, Result};

const FILE: &str = "setup-code.txt";
const GROUP_LEN: usize = 4;
const GROUPS: usize = 3;
/// No 0/O, 1/I/L or U, so a code can be copied by hand from a terminal.
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTVWXYZ";

/// The code to show, created on first use. `preset` comes from `OBSIDIAN_SETUP_CODE` and is never written to disk.
pub fn ensure(data_dir: &Path, preset: Option<&str>) -> Result<String> {
	if let Some(code) = preset {
		return Ok(code.to_owned());
	}
	if let Some(code) = read(data_dir)? {
		return Ok(code);
	}
	let code = generate();
	let mut options = fs::OpenOptions::new();
	options.write(true).create(true).truncate(true);
	#[cfg(unix)]
	{
		use std::os::unix::fs::OpenOptionsExt;
		options.mode(0o600);
	}
	options.open(path(data_dir))?.write_all(code.as_bytes())?;
	Ok(code)
}

pub fn read(data_dir: &Path) -> Result<Option<String>> {
	match fs::read_to_string(path(data_dir)) {
		Ok(code) => Ok(Some(code.trim().to_owned()).filter(|code| !code.is_empty())),
		Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
		Err(error) => Err(error.into()),
	}
}

pub fn verify(data_dir: &Path, preset: Option<&str>, given: &str) -> Result<()> {
	let expected = ensure(data_dir, preset)?;
	// Comparing digests keeps the time taken independent of how much of the code was right.
	if hash_token(&normalize(&expected)) == hash_token(&normalize(given)) {
		Ok(())
	} else {
		Err(CommonError::Forbidden("the setup code is not correct".into()))
	}
}

pub fn discard(data_dir: &Path) {
	if let Err(error) = fs::remove_file(path(data_dir))
		&& error.kind() != ErrorKind::NotFound
	{
		tracing::warn!(%error, "could not remove the used setup code");
	}
}

fn path(data_dir: &Path) -> PathBuf {
	data_dir.join(FILE)
}

fn generate() -> String {
	let group = || (0..GROUP_LEN).map(|_| char::from(ALPHABET[rand::random_range(0..ALPHABET.len())])).collect::<String>();
	(0..GROUPS).map(|_| group()).collect::<Vec<_>>().join("-")
}

fn normalize(code: &str) -> String {
	code.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_code_survives_restarts_and_ignores_case_and_dashes() {
		let dir = tempfile::tempdir().unwrap();
		let code = ensure(dir.path(), None).unwrap();
		assert_eq!(ensure(dir.path(), None).unwrap(), code);
		assert_eq!(read(dir.path()).unwrap().as_deref(), Some(code.as_str()));
		assert!(verify(dir.path(), None, &code.replace('-', " ").to_lowercase()).is_ok());
		assert!(verify(dir.path(), None, "").is_err());
		discard(dir.path());
		assert!(verify(dir.path(), None, &code).is_err(), "a used code stops working");
	}

	#[test]
	fn a_preset_code_is_not_written_down() {
		let dir = tempfile::tempdir().unwrap();
		assert_eq!(ensure(dir.path(), Some("from-env")).unwrap(), "from-env");
		assert!(read(dir.path()).unwrap().is_none());
		assert!(verify(dir.path(), Some("from-env"), "from-env").is_ok());
	}
}
