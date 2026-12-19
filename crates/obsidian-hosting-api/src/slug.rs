use std::borrow::Borrow;
use std::fmt;
use std::str::FromStr;

use rustrict::{CensorStr, Type};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::reserved::{ACCOUNT_RESERVED, SERVER_RESERVED};

pub const MAX_SLUG_LEN: usize = 63;
pub const CONTAINER_PREFIX: &str = "acct-";
/// Short enough that the container name `acct-{account}` is still one DNS label on the hosting network.
pub const MAX_ACCOUNT_SLUG_LEN: usize = MAX_SLUG_LEN - CONTAINER_PREFIX.len();

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SlugError {
	#[error("the name is empty")]
	Empty,
	#[error("the name is longer than {0} characters")]
	TooLong(usize),
	#[error("the name may only contain a-z, 0-9 and '-', not {0:?}")]
	InvalidChar(char),
	#[error("the name may not start or end with '-'")]
	EdgeHyphen,
	#[error("the name may not have '--' as its third and fourth characters")]
	ReservedHyphens,
	#[error("\"{0}\" is reserved")]
	Reserved(String),
	#[error("the name is not allowed")]
	Abusive,
}

pub(crate) fn check_label(value: &str, max: usize) -> Result<(), SlugError> {
	if value.is_empty() {
		return Err(SlugError::Empty);
	}
	if value.len() > max {
		return Err(SlugError::TooLong(max));
	}
	if let Some(invalid) = value.chars().find(|c| !matches!(c, 'a'..='z' | '0'..='9' | '-')) {
		return Err(SlugError::InvalidChar(invalid));
	}
	if value.starts_with('-') || value.ends_with('-') {
		return Err(SlugError::EdgeHyphen);
	}
	Ok(())
}

/// RFC 5891 reserves `??--` for encoded labels such as `xn--`, which browsers render as other text.
fn check_syntax(value: &str, max: usize) -> Result<(), SlugError> {
	check_label(value, max)?;
	if value.get(2..4) == Some("--") {
		return Err(SlugError::ReservedHyphens);
	}
	Ok(())
}

fn check_policy(value: &str, reserved: &[&str]) -> Result<(), SlugError> {
	if reserved.binary_search(&value).is_ok() {
		return Err(SlugError::Reserved(value.to_owned()));
	}
	if is_abusive(value) {
		return Err(SlugError::Abusive);
	}
	Ok(())
}

/// rustrict rates these identity words as sexual. They are blanked before the check, so
/// `queer-smp` passes while the rest of the name is still checked.
const IDENTITY_TERMS: &[&str] =
	&["asexual", "bisexual", "heterosexual", "homosexual", "lesbian", "pansexual", "queer", "transsexual"];

fn is_abusive(value: &str) -> bool {
	let text = IDENTITY_TERMS.iter().fold(value.replace('-', " "), |text, term| text.replace(term, " "));
	text.as_str().is(Type::INAPPROPRIATE & Type::MODERATE_OR_HIGHER)
}

fn trim_to(value: &str, max: usize) -> &str {
	value[..value.len().min(max)].trim_end_matches('-')
}

fn suggest(name: &str, max: usize) -> Option<String> {
	let slugged = slug::slugify(name);
	let trimmed = trim_to(&slugged, max);
	check_syntax(trimmed, max).ok()?;
	Some(trimmed.to_owned())
}

fn with_suffix(base: &str, n: u32, max: usize) -> String {
	let suffix = format!("-{n}");
	format!("{}{suffix}", trim_to(base, max - suffix.len()))
}

macro_rules! slug_type {
	($(#[$meta:meta])* $name:ident, $max:expr, $reserved:expr) => {
		$(#[$meta])*
		///
		/// Deserialising checks only the DNS label syntax, so names accepted earlier stay readable
		/// when the reserved list or the abuse filter grows. New names go through `parse_new`.
		#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema)]
		#[serde(try_from = "String", into = "String")]
		#[schema(value_type = String, example = "survival")]
		pub struct $name(String);

		impl $name {
			pub const MAX_LEN: usize = $max;

			pub fn parse(value: &str) -> Result<Self, SlugError> {
				check_syntax(value, $max)?;
				Ok(Self(value.to_owned()))
			}

			pub fn parse_new(value: &str) -> Result<Self, SlugError> {
				let slug = Self::parse(value)?;
				check_policy(value, $reserved)?;
				Ok(slug)
			}

			/// A syntactically valid slug derived from a display name. It may still be reserved,
			/// abusive or taken, so callers pass it through `parse_new` and `with_suffix`.
			pub fn suggest(name: &str) -> Option<Self> {
				suggest(name, $max).map(Self)
			}

			pub fn with_suffix(&self, n: u32) -> Self {
				Self(with_suffix(&self.0, n, $max))
			}

			pub fn as_str(&self) -> &str {
				&self.0
			}
		}

		impl TryFrom<String> for $name {
			type Error = SlugError;

			fn try_from(value: String) -> Result<Self, SlugError> {
				check_syntax(&value, $max)?;
				Ok(Self(value))
			}
		}

		impl From<$name> for String {
			fn from(slug: $name) -> String {
				slug.0
			}
		}

		impl FromStr for $name {
			type Err = SlugError;

			fn from_str(value: &str) -> Result<Self, SlugError> {
				Self::parse(value)
			}
		}

		impl fmt::Display for $name {
			fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
				f.write_str(&self.0)
			}
		}

		impl AsRef<str> for $name {
			fn as_ref(&self) -> &str {
				&self.0
			}
		}

		impl Borrow<str> for $name {
			fn borrow(&self) -> &str {
				&self.0
			}
		}
	};
}

slug_type!(
	/// The globally unique account label in `{account}.{domain}`. The host agent owns it.
	AccountSlug,
	MAX_ACCOUNT_SLUG_LEN,
	ACCOUNT_RESERVED
);

slug_type!(
	/// A server label in `{server}.{account}.{domain}`, unique within its account.
	ServerSlug,
	MAX_SLUG_LEN,
	SERVER_RESERVED
);

#[cfg(test)]
#[path = "slug_tests.rs"]
mod tests;
