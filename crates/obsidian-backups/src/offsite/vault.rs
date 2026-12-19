//! Client-side encryption for off-site backups. The key comes from the passphrase through Argon2id, so the bucket never
//! sees a key or plaintext. Object names of chunks are keyed hashes, so the bucket cannot match them to known files.

use argon2::Argon2;
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use obsidian_common::{CommonError, Result};
use serde::{Deserialize, Serialize};

const FORMAT: u32 = 1;
const SALT_BYTES: usize = 16;
const NONCE_BYTES: usize = 24;
const CHECK: &[u8] = b"obsidian off-site backups";
const CHECK_CONTEXT: &[u8] = b"header";
const DATA_KEY_CONTEXT: &str = "obsidian off-site backups v1 data key";
const NAME_KEY_CONTEXT: &str = "obsidian off-site backups v1 object names";

/// Stored in plain text at the root of the target, so another panel with the same passphrase can read the backups.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Header {
	format: u32,
	salt: String,
	check: String,
}

pub(crate) struct Vault {
	cipher: XChaCha20Poly1305,
	names: [u8; 32],
}

impl Vault {
	pub fn create(passphrase: &str) -> Result<(Header, Self)> {
		let salt = rand::random::<[u8; SALT_BYTES]>();
		let vault = Self::derive(passphrase, &salt)?;
		let check = vault.seal(CHECK_CONTEXT, CHECK)?;
		Ok((Header { format: FORMAT, salt: hex::encode(salt), check: hex::encode(check) }, vault))
	}

	pub fn unlock(header: &Header, passphrase: &str) -> Result<Self> {
		if header.format != FORMAT {
			return Err(CommonError::Invalid("the backups in this bucket were written by a newer version of the panel".into()));
		}
		let salt = hex::decode(&header.salt).map_err(|_| damaged_header())?;
		let check = hex::decode(&header.check).map_err(|_| damaged_header())?;
		let vault = Self::derive(passphrase, &salt)?;
		match vault.open(CHECK_CONTEXT, &check) {
			Ok(plain) if plain == CHECK => Ok(vault),
			_ => Err(CommonError::Invalid(
				"the passphrase does not match the one the backups in this bucket were encrypted with".into(),
			)),
		}
	}

	fn derive(passphrase: &str, salt: &[u8]) -> Result<Self> {
		let mut master = [0u8; 32];
		Argon2::default()
			.hash_password_into(passphrase.as_bytes(), salt, &mut master)
			.map_err(|error| CommonError::Other(format!("could not derive the backup key: {error}")))?;
		let data = blake3::derive_key(DATA_KEY_CONTEXT, &master);
		let names = blake3::derive_key(NAME_KEY_CONTEXT, &master);
		Ok(Self { cipher: XChaCha20Poly1305::new(&data.into()), names })
	}

	/// Encrypts `plain`. `context` is authenticated too, so an object moved to another name fails to open.
	pub fn seal(&self, context: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
		let nonce = rand::random::<[u8; NONCE_BYTES]>();
		let sealed = self
			.cipher
			.encrypt(&nonce.into(), Payload { msg: plain, aad: context })
			.map_err(|_| CommonError::Other("could not encrypt a backup object".into()))?;
		Ok([nonce.as_slice(), sealed.as_slice()].concat())
	}

	pub fn open(&self, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>> {
		let (nonce, body) = sealed.split_at_checked(NONCE_BYTES).ok_or_else(undecryptable)?;
		let nonce: [u8; NONCE_BYTES] = nonce.try_into().map_err(|_| undecryptable())?;
		self.cipher.decrypt(&nonce.into(), Payload { msg: body, aad: context }).map_err(|_| undecryptable())
	}

	pub fn chunk_name(&self, hash: &str) -> String {
		blake3::keyed_hash(&self.names, hash.as_bytes()).to_hex().to_string()
	}
}

fn damaged_header() -> CommonError {
	CommonError::Other("the encryption header in the bucket is damaged".into())
}

fn undecryptable() -> CommonError {
	CommonError::Other("an off-site backup object could not be decrypted; it is damaged or was replaced".into())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_same_passphrase_unlocks_what_it_sealed() {
		let (header, vault) = Vault::create("correct horse battery").unwrap();
		let sealed = vault.seal(b"chunk", b"world data").unwrap();
		let reopened = Vault::unlock(&header, "correct horse battery").unwrap();
		assert_eq!(reopened.open(b"chunk", &sealed).unwrap(), b"world data");
		assert_eq!(reopened.chunk_name("abc"), vault.chunk_name("abc"));
	}

	#[test]
	fn a_wrong_passphrase_is_refused() {
		let (header, _) = Vault::create("correct horse battery").unwrap();
		let error = Vault::unlock(&header, "incorrect horse battery").err().unwrap();
		assert!(error.to_string().contains("passphrase does not match"));
	}

	#[test]
	fn objects_only_open_under_their_own_name() {
		let (_, vault) = Vault::create("correct horse battery").unwrap();
		let sealed = vault.seal(b"snapshot-a", b"manifest").unwrap();
		assert!(vault.open(b"snapshot-b", &sealed).is_err());
		assert!(vault.open(b"snapshot-a", &sealed[..10]).is_err());
	}

	#[test]
	fn chunk_names_hide_the_content_hash() {
		let (_, vault) = Vault::create("correct horse battery").unwrap();
		let (_, other) = Vault::create("correct horse battery").unwrap();
		let hash = blake3::hash(b"data").to_hex().to_string();
		assert_ne!(vault.chunk_name(&hash), hash);
		assert_ne!(vault.chunk_name(&hash), other.chunk_name(&hash));
	}
}
