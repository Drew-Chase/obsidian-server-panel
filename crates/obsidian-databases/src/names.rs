use obsidian_common::{CommonError, InstanceId, Result};

const LOWER_ALPHANUMERIC: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const ALPHANUMERIC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const PASSWORD_LENGTH: usize = 24;
const USER_SUFFIX_LENGTH: usize = 10;
pub const MAX_SUFFIX_LENGTH: usize = 40;
const MAX_REMOTE_LENGTH: usize = 255;
const MAX_HOST_NAME_LENGTH: usize = 64;
pub const ANY_REMOTE: &str = "%";

/// `s{instance}_{suffix}`, so databases of different servers never collide on a shared host.
pub fn database_name(instance: InstanceId, requested: &str) -> Result<String> {
	let suffix = requested.trim().to_ascii_lowercase();
	if suffix.is_empty() || suffix.len() > MAX_SUFFIX_LENGTH {
		return Err(CommonError::Invalid(format!("the database name must be 1 to {MAX_SUFFIX_LENGTH} characters")));
	}
	if !suffix.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_') {
		return Err(CommonError::Invalid("the database name may only contain letters, digits and underscores".into()));
	}
	Ok(format!("s{instance}_{suffix}"))
}

/// At most 32 characters, the MySQL limit, for any instance id.
pub fn username(instance: InstanceId) -> String {
	format!("u{instance}_{}", random(LOWER_ALPHANUMERIC, USER_SUFFIX_LENGTH))
}

/// Alphanumeric only, so it can sit in a SQL literal, a JDBC URL or a plugin config without escaping.
pub fn password() -> String {
	random(ALPHANUMERIC, PASSWORD_LENGTH)
}

fn random(alphabet: &[u8], length: usize) -> String {
	(0..length).map(|_| char::from(alphabet[rand::random_range(0..alphabet.len())])).collect()
}

/// The host part of a MySQL account: `%`, an address, a hostname, a `%` pattern or `address/netmask`.
pub fn remote(requested: Option<&str>) -> Result<String> {
	let value = requested.map(str::trim).filter(|value| !value.is_empty()).unwrap_or(ANY_REMOTE);
	let allowed = |byte: u8| byte.is_ascii_alphanumeric() || b".%_:-/".contains(&byte);
	if value.len() > MAX_REMOTE_LENGTH || !value.bytes().all(allowed) {
		return Err(CommonError::Invalid(
			"connections may come from %, an address, a hostname or address/netmask".into(),
		));
	}
	Ok(value.to_owned())
}

pub fn host_name(requested: &str) -> Result<String> {
	let value = requested.trim();
	if value.is_empty() || value.chars().count() > MAX_HOST_NAME_LENGTH {
		return Err(CommonError::Invalid(format!("the host name must be 1 to {MAX_HOST_NAME_LENGTH} characters")));
	}
	Ok(value.to_owned())
}

pub fn address(requested: &str, label: &str) -> Result<String> {
	let value = requested.trim();
	if value.is_empty() || value.chars().any(char::is_whitespace) || value.contains('/') {
		return Err(CommonError::Invalid(format!("enter a valid {label}")));
	}
	Ok(value.to_owned())
}

pub fn ident(name: &str) -> String {
	format!("`{}`", name.replace('`', "``"))
}

pub fn literal(value: &str) -> String {
	format!("'{}'", value.replace('\\', "\\\\").replace('\'', "''"))
}

pub fn account(username: &str, remote: &str) -> String {
	format!("{}@{}", literal(username), literal(remote))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn database_names_are_prefixed_and_restricted() {
		assert_eq!(database_name(7, " LuckPerms_1 ").unwrap(), "s7_luckperms_1");
		assert!(database_name(7, "").is_err());
		assert!(database_name(7, "a-b").is_err());
		assert!(database_name(7, "a`b").is_err());
		assert!(database_name(7, &"a".repeat(MAX_SUFFIX_LENGTH + 1)).is_err());
		assert!(database_name(i64::MAX, &"a".repeat(MAX_SUFFIX_LENGTH)).unwrap().len() <= 64);
	}

	#[test]
	fn generated_credentials_fit_mysql_limits() {
		let user = username(i64::MAX);
		assert!(user.len() <= 32);
		assert!(user.starts_with(&format!("u{}_", i64::MAX)));
		let secret = password();
		assert_eq!(secret.len(), PASSWORD_LENGTH);
		assert!(secret.bytes().all(|byte| byte.is_ascii_alphanumeric()));
		assert_ne!(password(), password());
	}

	#[test]
	fn remotes_default_to_any_and_reject_quotes() {
		assert_eq!(remote(None).unwrap(), "%");
		assert_eq!(remote(Some("  ")).unwrap(), "%");
		assert_eq!(remote(Some("192.168.1.0/255.255.255.0")).unwrap(), "192.168.1.0/255.255.255.0");
		assert_eq!(remote(Some("10.0.%")).unwrap(), "10.0.%");
		assert!(remote(Some("x' OR '1")).is_err());
		assert!(remote(Some("a b")).is_err());
	}

	#[test]
	fn quoting_escapes_delimiters() {
		assert_eq!(ident("a`b"), "`a``b`");
		assert_eq!(literal(r"it's\"), r"'it''s\\'");
		assert_eq!(account("u1_x", "%"), "'u1_x'@'%'");
	}
}
