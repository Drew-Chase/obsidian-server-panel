//! Child processes start from these variables only, so panel settings and secrets never reach servers, mods or installers.

use std::ffi::{OsStr, OsString};

const SHARED: &[&str] = &[
	"PATH",
	"HOME",
	"USER",
	"LOGNAME",
	"SHELL",
	"LANG",
	"LANGUAGE",
	"TZ",
	"TMPDIR",
	"TMP",
	"TEMP",
	"JAVA_HOME",
	"LD_LIBRARY_PATH",
	"DYLD_LIBRARY_PATH",
	"NIX_LD",
	"NIX_LD_LIBRARY_PATH",
];
const WINDOWS: &[&str] = &[
	"SystemRoot",
	"SystemDrive",
	"windir",
	"ComSpec",
	"PATHEXT",
	"USERNAME",
	"USERPROFILE",
	"USERDOMAIN",
	"COMPUTERNAME",
	"HOMEDRIVE",
	"HOMEPATH",
	"APPDATA",
	"LOCALAPPDATA",
	"ProgramData",
	"ProgramFiles",
	"ProgramFiles(x86)",
	"ProgramW6432",
	"CommonProgramFiles",
	"CommonProgramFiles(x86)",
	"CommonProgramW6432",
	"PUBLIC",
	"OS",
	"NUMBER_OF_PROCESSORS",
	"PROCESSOR_ARCHITECTURE",
];
const NETWORK: &[&str] = &["http_proxy", "https_proxy", "no_proxy", "all_proxy", "SSL_CERT_FILE", "SSL_CERT_DIR"];
const LOCALE_PREFIX: &str = "LC_";

type Variable = (OsString, OsString);

/// Variables for a Minecraft server, which runs third-party mods and plugins.
pub fn server_env() -> impl Iterator<Item = Variable> {
	std::env::vars_os().filter(|(name, _)| is_shared(name))
}

/// Variables for installers and build tools, which also need the machine's proxy and certificate settings.
pub fn installer_env() -> impl Iterator<Item = Variable> {
	std::env::vars_os().filter(|(name, _)| is_shared(name) || listed(NETWORK, name))
}

fn is_shared(name: &OsStr) -> bool {
	listed(SHARED, name)
		|| (cfg!(windows) && listed(WINDOWS, name))
		|| name.to_str().is_some_and(|name| name.starts_with(LOCALE_PREFIX))
}

fn listed(names: &[&str], name: &OsStr) -> bool {
	names.iter().any(|listed| name.eq_ignore_ascii_case(listed))
}

#[cfg(test)]
mod tests {
	use std::ffi::OsStr;

	use super::{NETWORK, is_shared, listed};

	#[test]
	fn panel_settings_and_credentials_are_not_shared() {
		for name in ["OBSIDIAN_ADMIN_PASSWORD", "OBSIDIAN_SMTP_PASSWORD", "OBSIDIAN_DATA_DIR", "AWS_SECRET_ACCESS_KEY", "HTTPS_PROXY"] {
			assert!(!is_shared(OsStr::new(name)), "{name} must stay in the panel");
		}
	}

	#[test]
	fn the_basics_and_locale_are_shared() {
		for name in ["PATH", "HOME", "TZ", "LC_ALL"] {
			assert!(is_shared(OsStr::new(name)), "{name} must reach servers");
		}
	}

	#[test]
	fn installers_see_proxies_in_either_case() {
		assert!(listed(NETWORK, OsStr::new("HTTPS_PROXY")));
		assert!(listed(NETWORK, OsStr::new("https_proxy")));
	}
}
