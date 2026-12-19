use obsidian_common::{CommonError, Result, UserId};
use ssh_key::{Algorithm, HashAlg, PublicKey};

use super::AuthService;
use crate::SshKeyInfo;

const NAME_MAX_CHARS: usize = 64;
const KEYS_PER_USER: i64 = 50;
const MIN_RSA_BITS: u32 = 2048;

/// A parsed OpenSSH public key that SFTP is willing to accept.
struct AcceptedKey {
	line: String,
	algorithm: String,
	fingerprint: String,
	comment: String,
}

fn parse_public_key(text: &str) -> Result<AcceptedKey> {
	let text = text.trim();
	if text.is_empty() || text.contains(['\n', '\r']) {
		return Err(CommonError::Invalid("paste one public key on a single line, for example the contents of id_ed25519.pub".into()));
	}
	let key = PublicKey::from_openssh(text)
		.map_err(|_| CommonError::Invalid("this is not an OpenSSH public key. Public keys start with ssh-ed25519, ecdsa-sha2- or ssh-rsa".into()))?;
	match key.algorithm() {
		Algorithm::Ed25519 | Algorithm::Ecdsa { .. } => {}
		Algorithm::Rsa { .. } => {
			if key.key_data().rsa().is_some_and(|rsa| rsa.key_size() < MIN_RSA_BITS) {
				return Err(CommonError::Invalid(format!("RSA keys must be at least {MIN_RSA_BITS} bits")));
			}
		}
		other => return Err(CommonError::Invalid(format!("{} keys are not supported, use Ed25519, ECDSA or RSA", other.as_str()))),
	}
	Ok(AcceptedKey {
		line: key.to_openssh().map_err(|e| CommonError::Invalid(e.to_string()))?,
		algorithm: key.algorithm().to_string(),
		fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
		comment: key.comment().to_string(),
	})
}

impl AuthService {
	pub async fn add_ssh_key(&self, user_id: UserId, name: &str, public_key: &str) -> Result<SshKeyInfo> {
		let key = parse_public_key(public_key)?;
		let name = match (name.trim(), key.comment.trim()) {
			("", "") => key.algorithm.clone(),
			("", comment) => comment.chars().take(NAME_MAX_CHARS).collect(),
			(given, _) => given.to_owned(),
		};
		if name.chars().count() > NAME_MAX_CHARS {
			return Err(CommonError::Invalid(format!("key name must be at most {NAME_MAX_CHARS} characters")));
		}
		let mut tx = self.pool().begin().await?;
		let (count, duplicate): (i64, i64) = sqlx::query_as(
			"SELECT COUNT(*), COALESCE(SUM(fingerprint = ?), 0) FROM ssh_keys WHERE user_id = ?",
		)
		.bind(&key.fingerprint)
		.bind(user_id)
		.fetch_one(&mut *tx)
		.await?;
		if duplicate > 0 {
			return Err(CommonError::Conflict("this key is already added".into()));
		}
		if count >= KEYS_PER_USER {
			return Err(CommonError::Invalid(format!("at most {KEYS_PER_USER} SSH keys per account")));
		}
		let info: SshKeyInfo = sqlx::query_as(
			"INSERT INTO ssh_keys (user_id, name, public_key, algorithm, fingerprint) VALUES (?, ?, ?, ?, ?) \
			 RETURNING id, name, algorithm, fingerprint, created_at, last_used_at",
		)
		.bind(user_id)
		.bind(&name)
		.bind(&key.line)
		.bind(&key.algorithm)
		.bind(&key.fingerprint)
		.fetch_one(&mut *tx)
		.await?;
		tx.commit().await?;
		self.record_event(Some(user_id), "ssh_key_added", None, Some(&format!("{name} ({})", key.fingerprint))).await?;
		Ok(info)
	}

	pub async fn list_ssh_keys(&self, user_id: UserId) -> Result<Vec<SshKeyInfo>> {
		Ok(sqlx::query_as(
			"SELECT id, name, algorithm, fingerprint, created_at, last_used_at FROM ssh_keys WHERE user_id = ? ORDER BY id",
		)
		.bind(user_id)
		.fetch_all(self.pool())
		.await?)
	}

	pub async fn delete_ssh_key(&self, user_id: UserId, id: i64) -> Result<()> {
		let removed: Option<(String, String)> =
			sqlx::query_as("DELETE FROM ssh_keys WHERE id = ? AND user_id = ? RETURNING name, fingerprint")
				.bind(id)
				.bind(user_id)
				.fetch_optional(self.pool())
				.await?;
		let Some((name, fingerprint)) = removed else {
			return Err(CommonError::NotFound(format!("ssh key {id}")));
		};
		self.record_event(Some(user_id), "ssh_key_removed", None, Some(&format!("{name} ({fingerprint})"))).await
	}
}
