use obsidian_common::{CommonError, Result};

const USERNAME_RANGE: std::ops::RangeInclusive<usize> = 3..=32;
const PASSWORD_MIN_CHARS: usize = 8;
const PASSWORD_MAX_BYTES: usize = 1024;
const EMAIL_MAX_BYTES: usize = 254;

pub fn username(value: &str) -> Result<()> {
	let valid = USERNAME_RANGE.contains(&value.len())
		&& value
			.chars()
			.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
	if valid {
		Ok(())
	} else {
		Err(CommonError::Invalid(
			"username must be 3-32 letters, digits, '_', '-' or '.'".into(),
		))
	}
}

pub fn password(value: &str) -> Result<()> {
	if value.chars().count() < PASSWORD_MIN_CHARS {
		return Err(CommonError::Invalid(format!(
			"password must be at least {PASSWORD_MIN_CHARS} characters"
		)));
	}
	if value.len() > PASSWORD_MAX_BYTES {
		return Err(CommonError::Invalid("password is too long".into()));
	}
	Ok(())
}

pub fn email(value: &str) -> Result<()> {
	let valid = value.len() <= EMAIL_MAX_BYTES
		&& !value.chars().any(char::is_whitespace)
		&& value
			.split_once('@')
			.is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
	if valid {
		Ok(())
	} else {
		Err(CommonError::Invalid("email address is not valid".into()))
	}
}

/// Trims the address, treats an empty one as none and validates the rest.
pub fn normalize_email(value: Option<&str>) -> Result<Option<String>> {
	match value.map(str::trim).filter(|value| !value.is_empty()) {
		Some(value) => {
			email(value)?;
			Ok(Some(value.to_owned()))
		}
		None => Ok(None),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn normalize_email_trims_and_drops_blank_addresses() {
		assert_eq!(normalize_email(Some("  a@b.io ")).unwrap().as_deref(), Some("a@b.io"));
		assert_eq!(normalize_email(Some("   ")).unwrap(), None);
		assert_eq!(normalize_email(None).unwrap(), None);
		assert!(normalize_email(Some("not-an-address")).is_err());
	}
}
