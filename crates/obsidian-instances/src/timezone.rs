//! The panel's timezone, handed to every server it starts, so the times a server prints in its console and logs match the
//! panel's instead of the host's or the container's.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use crate::manager::InstanceManager;

impl InstanceManager {
	/// Servers started from now on write their times in `zone`, an IANA name such as `Europe/Berlin`. A running server
	/// keeps the zone it started with.
	pub fn set_timezone(&self, zone: &str) {
		*self.timezone.write().unwrap_or_else(PoisonError::into_inner) = Some(zone.to_owned());
	}

	fn timezone(&self) -> Option<String> {
		self.timezone.read().unwrap_or_else(PoisonError::into_inner).clone()
	}

	/// Java reads its zone from this property on every platform. On Windows it ignores `TZ`.
	pub(crate) fn timezone_flag(&self) -> Option<String> {
		self.timezone().map(|zone| java_flag(&zone))
	}

	/// Native servers, and anything a Java server starts, read `TZ`. Windows programs expect another syntax there, and
	/// would read an IANA name as UTC, so it is left alone.
	pub(crate) fn add_timezone(&self, env: &mut BTreeMap<String, String>) {
		if cfg!(unix)
			&& let Some(zone) = self.timezone()
		{
			env.insert("TZ".to_owned(), zone);
		}
	}
}

fn java_flag(zone: &str) -> String {
	format!("-Duser.timezone={zone}")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_java_flag_names_the_zone() {
		assert_eq!(java_flag("America/Chicago"), "-Duser.timezone=America/Chicago");
	}
}
