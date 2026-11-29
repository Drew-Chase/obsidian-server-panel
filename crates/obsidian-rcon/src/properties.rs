//! The RCON password lives in `server.properties`, so every place that shows or archives that file blanks it.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;

/// Minecraft binds RCON to `server-ip` when one is set, so connect there, and to loopback otherwise.
pub fn rcon_address(server_ip: Option<&str>, port: u16) -> SocketAddr {
	let ip = server_ip
		.and_then(|ip| ip.trim().parse::<IpAddr>().ok())
		.filter(|ip| !ip.is_unspecified())
		.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
	SocketAddr::new(ip, port)
}

pub const REDACTED: &str = "********";
const FILE: &str = "server.properties";
const PASSWORD_KEY: &str = "rcon.password";

pub fn is_properties_file(path: &Path) -> bool {
	path.file_name().is_some_and(|name| name == FILE)
}

/// Blanks the RCON password in raw `server.properties` text and leaves every other line as it is.
pub fn redact_properties_text(text: &str) -> String {
	let mut redacted = String::with_capacity(text.len());
	for line in text.split_inclusive('\n') {
		let body = line.trim_end_matches(['\r', '\n']);
		if is_password_line(body) {
			redacted.push_str(PASSWORD_KEY);
			redacted.push('=');
			redacted.push_str(REDACTED);
			redacted.push_str(&line[body.len()..]);
		} else {
			redacted.push_str(line);
		}
	}
	redacted
}

fn is_password_line(line: &str) -> bool {
	let content = line.trim_start();
	!content.starts_with(['#', '!'])
		&& content
			.split(|character: char| matches!(character, '=' | ':') || character.is_whitespace())
			.next()
			.is_some_and(|key| key == PASSWORD_KEY)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn blanks_only_the_password_line() {
		let text = "# comment\r\nrcon.password=secret\r\nrcon.port=25600\nmotd = rcon.password is here\n";
		assert_eq!(
			redact_properties_text(text),
			"# comment\r\nrcon.password=********\r\nrcon.port=25600\nmotd = rcon.password is here\n"
		);
	}

	#[test]
	fn connects_to_server_ip_unless_it_is_blank_or_unspecified() {
		assert_eq!(rcon_address(Some("192.168.1.5"), 25600), "192.168.1.5:25600".parse().unwrap());
		for ip in [None, Some(""), Some("0.0.0.0"), Some("not an ip")] {
			assert_eq!(rcon_address(ip, 25600), "127.0.0.1:25600".parse().unwrap());
		}
	}

	#[test]
	fn recognises_the_properties_file_at_any_depth() {
		assert!(is_properties_file(Path::new("/srv/instance/server.properties")));
		assert!(!is_properties_file(Path::new("/srv/instance/server.properties.bak")));
	}
}
