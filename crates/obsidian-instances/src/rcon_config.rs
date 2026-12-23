//! The RCON keys the panel owns in `server.properties`. They are rewritten from the instance record before every launch,
//! so the Properties tab cannot change them, and the password is blanked wherever the file is shown.

use std::collections::BTreeMap;

use obsidian_auth::generate_token;
use obsidian_common::{CommonError, Result};
pub use obsidian_rcon::{REDACTED, is_properties_file as is_server_properties, redact_properties_text as redact_text};

use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::pack_defaults;
use crate::properties;

pub(crate) const PASSWORD_KEY: &str = "rcon.password";
const MANAGED_KEYS: [&str; 5] = ["server-port", "enable-rcon", "rcon.port", PASSWORD_KEY, "broadcast-rcon-to-ops"];

#[derive(Debug, Clone, Copy)]
pub struct RconSettings {
	pub game_port: u16,
	pub enabled: bool,
	pub rcon_port: u16,
}

pub fn apply(properties: &mut BTreeMap<String, String>, settings: RconSettings) {
	let password = properties
		.get(PASSWORD_KEY)
		.filter(|password| !password.is_empty() && password.as_str() != REDACTED)
		.cloned()
		.unwrap_or_else(generate_token);
	properties.insert("server-port".into(), settings.game_port.to_string());
	properties.insert("enable-rcon".into(), settings.enabled.to_string());
	properties.insert("rcon.port".into(), settings.rcon_port.to_string());
	properties.insert(PASSWORD_KEY.into(), password);
	properties.insert("broadcast-rcon-to-ops".into(), "false".into());
}

/// Takes the managed keys from `stored`, so a save from the Properties tab cannot change them.
pub fn keep_stored(requested: &mut BTreeMap<String, String>, stored: &BTreeMap<String, String>) {
	for key in MANAGED_KEYS {
		match stored.get(key) {
			Some(value) => requested.insert(key.into(), value.clone()),
			None => requested.remove(key),
		};
	}
}

pub fn redact_map(mut properties: BTreeMap<String, String>) -> BTreeMap<String, String> {
	if let Some(password) = properties.get_mut(PASSWORD_KEY) {
		*password = REDACTED.into();
	}
	properties
}

impl InstanceManager {
	pub(crate) async fn write_managed_properties(&self, instance: &Instance) -> Result<()> {
		if instance.loader.is_bedrock() {
			return self.write_bedrock_properties(instance).await;
		}
		let rcon_port = instance
			.rcon_port
			.ok_or_else(|| CommonError::Other(format!("instance {} has no RCON port", instance.id)))?;
		let mut current = properties::read(&instance.directory).await?;
		let before = current.clone();
		let adopted = pack_defaults::adopt(&instance.directory, &mut current).await?;
		apply(&mut current, RconSettings { game_port: instance.port, enabled: instance.rcon_enabled, rcon_port });
		if current != before {
			properties::write(&instance.directory, &current).await?;
		}
		if adopted {
			pack_defaults::mark_adopted(&instance.directory).await?;
		}
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
		pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
	}

	fn settings() -> RconSettings {
		RconSettings { game_port: 25565, enabled: true, rcon_port: 25600 }
	}

	#[test]
	fn apply_writes_the_managed_keys_and_keeps_a_password() {
		let mut properties = map(&[("motd", "hello"), ("rcon.password", "kept")]);
		apply(&mut properties, settings());
		assert_eq!(properties["motd"], "hello");
		assert_eq!(properties["rcon.password"], "kept");
		assert_eq!(properties["enable-rcon"], "true");
		assert_eq!(properties["rcon.port"], "25600");
		assert_eq!(properties["server-port"], "25565");
		assert_eq!(properties["broadcast-rcon-to-ops"], "false");
	}

	#[test]
	fn apply_replaces_a_blank_or_redacted_password() {
		for stored in ["", REDACTED] {
			let mut properties = map(&[("rcon.password", stored)]);
			apply(&mut properties, settings());
			assert!(!properties["rcon.password"].is_empty());
			assert_ne!(properties["rcon.password"], REDACTED);
		}
	}

	#[test]
	fn keep_stored_restores_managed_keys_and_leaves_the_rest() {
		let stored = map(&[("rcon.port", "25600"), ("rcon.password", "secret"), ("motd", "old")]);
		let mut requested = map(&[("rcon.port", "1"), ("enable-rcon", "false"), ("motd", "new")]);
		keep_stored(&mut requested, &stored);
		assert_eq!(requested["rcon.port"], "25600");
		assert_eq!(requested["rcon.password"], "secret");
		assert!(!requested.contains_key("enable-rcon"));
		assert_eq!(requested["motd"], "new");
	}

	#[test]
	fn redact_map_blanks_the_password() {
		let redacted = redact_map(map(&[("rcon.password", "secret"), ("motd", "hi")]));
		assert_eq!(redacted["rcon.password"], REDACTED);
		assert_eq!(redacted["motd"], "hi");
	}
}
