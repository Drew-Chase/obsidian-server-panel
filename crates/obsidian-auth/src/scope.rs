use std::net::IpAddr;

use ipnet::IpNet;
use obsidian_common::{CommonError, InstanceId, Result};

use crate::Permission;

pub(crate) const MAX_ADDRESS_RULES: usize = 32;

/// What a limited API token may reach. Tokens without a permission or server limit carry no scope and act with all of their owner's rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenScope {
	pub token_id: i64,
	pub permissions: Permission,
	/// `None` reaches every server its owner can.
	pub instances: Option<Vec<InstanceId>>,
	/// The owner is an administrator. A limited token never acts as one outside the servers it reaches.
	pub owner_is_admin: bool,
}

impl TokenScope {
	pub fn reaches(&self, instance: InstanceId) -> bool {
		self.instances.as_ref().is_none_or(|ids| ids.contains(&instance))
	}

	pub fn restrict(&self, instance: InstanceId, granted: Permission) -> Permission {
		if self.reaches(instance) { granted & self.permissions } else { Permission::empty() }
	}
}

/// Accepts single addresses and CIDR ranges, and stores each as its network so `10.0.0.7/8` and `10.0.0.0/8` are the same rule.
pub(crate) fn parse_networks(rules: &[String]) -> Result<Vec<IpNet>> {
	if rules.len() > MAX_ADDRESS_RULES {
		return Err(CommonError::Invalid(format!("a token allows at most {MAX_ADDRESS_RULES} addresses or ranges")));
	}
	let mut networks: Vec<IpNet> = Vec::with_capacity(rules.len());
	for rule in rules.iter().map(|rule| rule.trim()).filter(|rule| !rule.is_empty()) {
		let network = match rule.parse::<IpNet>() {
			Ok(network) => network.trunc(),
			Err(_) => rule
				.parse::<IpAddr>()
				.map(|ip| IpNet::from(ip.to_canonical()))
				.map_err(|_| CommonError::Invalid(format!("{rule} is not an IP address or CIDR range")))?,
		};
		if !networks.contains(&network) {
			networks.push(network);
		}
	}
	Ok(networks)
}

pub(crate) fn address_allowed(networks: &[IpNet], ip: Option<IpAddr>) -> bool {
	if networks.is_empty() {
		return true;
	}
	ip.map(|ip| ip.to_canonical()).is_some_and(|ip| networks.iter().any(|network| network.contains(&ip)))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn rules(values: &[&str]) -> Vec<String> {
		values.iter().map(|value| (*value).to_owned()).collect()
	}

	#[test]
	fn normalises_addresses_and_ranges() {
		let networks = parse_networks(&rules(&["10.1.2.3/8", " 192.168.1.5 ", "2001:db8::1/32", "", "10.0.0.0/8"])).unwrap();
		let shown: Vec<String> = networks.iter().map(ToString::to_string).collect();
		assert_eq!(shown, ["10.0.0.0/8", "192.168.1.5/32", "2001:db8::/32"]);
	}

	#[test]
	fn rejects_garbage_and_too_many_rules() {
		assert!(parse_networks(&rules(&["example.com"])).is_err());
		assert!(parse_networks(&rules(&["10.0.0.0/33"])).is_err());
		let many: Vec<String> = (0..=MAX_ADDRESS_RULES).map(|n| format!("10.0.0.{n}")).collect();
		assert!(parse_networks(&many).is_err());
	}

	#[test]
	fn matches_mapped_ipv4_and_refuses_unknown_addresses() {
		let networks = parse_networks(&rules(&["203.0.113.0/24"])).unwrap();
		assert!(address_allowed(&networks, Some("203.0.113.9".parse().unwrap())));
		assert!(address_allowed(&networks, Some("::ffff:203.0.113.9".parse().unwrap())));
		assert!(!address_allowed(&networks, Some("198.51.100.1".parse().unwrap())));
		assert!(!address_allowed(&networks, None));
		assert!(address_allowed(&[], None));
	}

	#[test]
	fn restricts_permissions_to_reached_servers() {
		let scope = TokenScope {
			token_id: 1,
			permissions: Permission::CONSOLE_READ | Permission::POWER_START,
			instances: Some(vec![7]),
			owner_is_admin: false,
		};
		assert_eq!(scope.restrict(7, Permission::all()), Permission::CONSOLE_READ | Permission::POWER_START);
		assert_eq!(scope.restrict(7, Permission::CONSOLE_READ), Permission::CONSOLE_READ);
		assert!(scope.restrict(8, Permission::all()).is_empty());
	}
}
