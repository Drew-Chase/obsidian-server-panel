use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const TWO_FACTOR_POLICY_KEY: &str = "security.two_factor";

/// SQL for the stored policy, so one query can tell whether a user still has to enrol.
macro_rules! policy_sql {
	() => {
		"coalesce((SELECT value FROM settings WHERE key = 'security.two_factor' AND value IN ('required', 'every_login')), 'optional')"
	};
}
pub(crate) use policy_sql;

/// Whether a user still has to set up an authenticator app before the panel lets them in. Reads `users.totp_enabled`.
macro_rules! pending_sql {
	() => {
		concat!("(totp_enabled = 0 AND ", crate::policy::policy_sql!(), " <> 'optional') AS two_factor_pending")
	};
}
pub(crate) use pending_sql;

/// Who has to use an authenticator app, and when it is asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TwoFactorPolicy {
	/// Each user decides.
	#[default]
	Optional,
	/// Everyone must set up an authenticator app. Trusted addresses still skip the code.
	Required,
	/// Everyone must set up an authenticator app and enter a code at every sign-in.
	EveryLogin,
}

impl TwoFactorPolicy {
	pub const fn as_str(self) -> &'static str {
		match self {
			Self::Optional => "optional",
			Self::Required => "required",
			Self::EveryLogin => "every_login",
		}
	}

	pub const fn requires_enrollment(self) -> bool {
		!matches!(self, Self::Optional)
	}
}

impl fmt::Display for TwoFactorPolicy {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.write_str(self.as_str())
	}
}

impl FromStr for TwoFactorPolicy {
	type Err = String;

	fn from_str(value: &str) -> Result<Self, Self::Err> {
		match value.trim() {
			"optional" => Ok(Self::Optional),
			"required" => Ok(Self::Required),
			"every_login" => Ok(Self::EveryLogin),
			other => Err(format!("unknown two-factor policy {other}")),
		}
	}
}

impl TryFrom<String> for TwoFactorPolicy {
	type Error = String;

	fn try_from(value: String) -> Result<Self, Self::Error> {
		value.parse()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn round_trips_through_text() {
		for policy in [TwoFactorPolicy::Optional, TwoFactorPolicy::Required, TwoFactorPolicy::EveryLogin] {
			assert_eq!(policy.as_str().parse::<TwoFactorPolicy>(), Ok(policy));
			assert_eq!(serde_json::to_string(&policy).unwrap(), format!("\"{policy}\""));
		}
		assert!("always".parse::<TwoFactorPolicy>().is_err());
	}

	#[test]
	fn sql_reads_the_same_key() {
		assert!(policy_sql!().contains(TWO_FACTOR_POLICY_KEY));
	}
}
