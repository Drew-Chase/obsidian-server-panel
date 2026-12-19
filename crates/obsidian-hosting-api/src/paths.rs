//! The host agent's HTTP API. Every request carries `Authorization: Bearer <token>`.

use crate::slug::AccountSlug;

pub const HEALTH: &str = "/api/v1/health";

/// Called by an account's panel with that account's token. The agent takes the account from
/// the token, never from the request.
pub mod panel {
	pub const ROUTES: &str = "/api/v1/panel/routes";
	pub const ROUTE_STATUS: &str = "/api/v1/panel/routes/status";
	pub const ACCOUNT: &str = "/api/v1/panel/account";
}

/// Called by billing with the service token.
pub mod billing {
	pub const ACCOUNTS: &str = "/api/v1/accounts";
	pub const ACCOUNT: &str = "/api/v1/accounts/{slug}";
	pub const ACCOUNT_TIER: &str = "/api/v1/accounts/{slug}/tier";
	pub const ACCOUNT_SUSPEND: &str = "/api/v1/accounts/{slug}/suspend";
	pub const ACCOUNT_RESUME: &str = "/api/v1/accounts/{slug}/resume";
	pub const ACCOUNT_RENAME: &str = "/api/v1/accounts/{slug}/rename";
	pub const TIERS: &str = "/api/v1/tiers";
	pub const PORTS: &str = "/api/v1/ports";
}

/// Fills the `{slug}` segment of a billing path template.
pub fn for_account(template: &str, account: &AccountSlug) -> String {
	template.replace("{slug}", account.as_str())
}

#[cfg(test)]
mod tests {
	use super::*;

	const ALL: [&str; 12] = [
		HEALTH,
		panel::ROUTES,
		panel::ROUTE_STATUS,
		panel::ACCOUNT,
		billing::ACCOUNTS,
		billing::ACCOUNT,
		billing::ACCOUNT_TIER,
		billing::ACCOUNT_SUSPEND,
		billing::ACCOUNT_RESUME,
		billing::ACCOUNT_RENAME,
		billing::TIERS,
		billing::PORTS,
	];

	#[test]
	fn paths_are_versioned_and_unique() {
		for path in ALL {
			assert!(path.starts_with("/api/v1/"), "{path}");
			assert!(!path.ends_with('/'), "{path}");
		}
		let unique: std::collections::HashSet<_> = ALL.iter().collect();
		assert_eq!(unique.len(), ALL.len());
	}

	#[test]
	fn panel_paths_carry_no_account() {
		for path in [panel::ROUTES, panel::ROUTE_STATUS, panel::ACCOUNT] {
			assert!(!path.contains('{'), "{path}");
		}
	}

	#[test]
	fn fills_the_account() {
		let account = AccountSlug::parse("drew").unwrap();
		assert_eq!(for_account(billing::ACCOUNT_TIER, &account), "/api/v1/accounts/drew/tier");
		assert_eq!(for_account(billing::TIERS, &account), billing::TIERS);
	}
}
