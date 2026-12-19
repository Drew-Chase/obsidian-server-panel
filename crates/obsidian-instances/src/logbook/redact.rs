use std::net::Ipv6Addr;
use std::str::FromStr;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::Serialize;
use utoipa::ToSchema;

static URL_CREDENTIALS: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)\b([a-z][a-z0-9+.-]*://)[^\s/@:]+(?::[^\s/@]*)?@").expect("valid pattern"));
static SECRET_PAIR: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(
		r#"(?i)(["']?[\w.-]*(?:password|passwd|passphrase|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|auth[_-]?key|credentials?)[\w.-]*["']?\s*[:=]\s*)("(?:[^"\\]|\\.)*"|'[^']*'|[^\s,;&"']+)"#,
	)
	.expect("valid pattern")
});
static SECRET_ARGUMENT: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"(?i)(\s--?(?:access[-_]?token|password|token|secret|api[-_]?key)\s+)\S+").expect("valid pattern")
});
static BEARER: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}").expect("valid pattern"));
static KNOWN_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(
		r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|xox[abprs]-[\w-]{10,}|AKIA[0-9A-Z]{16}|eyJ[\w-]{8,}\.[\w-]{8,}\.[\w-]+|sk-[A-Za-z0-9_-]{20,}|[MN][A-Za-z\d]{23}\.[\w-]{6}\.[\w-]{27,})\b|https://(?:ptb\.|canary\.)?discord(?:app)?\.com/api/webhooks/\d+/[\w-]+",
	)
	.expect("valid pattern")
});
static EMAIL: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+").expect("valid pattern"));
static IPV4: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?:\d{1,3}\.){3}\d{1,3}").expect("valid pattern"));
static IPV6: LazyLock<Regex> =
	LazyLock::new(|| Regex::new(r"(?i)[0-9a-f]{0,4}(?::[0-9a-f]{0,4}){2,7}").expect("valid pattern"));
static HOME_DIRECTORY: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r#"(?i)(/home/|/Users/|[A-Z]:[\\/]Users[\\/])[^/\\\s:'"]+"#).expect("valid pattern")
});

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct RedactionCounts {
	pub ip_addresses: u32,
	pub emails: u32,
	pub secrets: u32,
	pub user_folders: u32,
}

impl RedactionCounts {
	pub fn total(&self) -> u32 {
		self.ip_addresses + self.emails + self.secrets + self.user_folders
	}
}

fn is_version_part(byte: Option<&u8>, following: bool) -> bool {
	byte.is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+') || (following && *b == b'-') || (!following && matches!(b, b'.' | b'-')))
}

fn public_ipv4(line: &str, found: &regex::Match) -> bool {
	let bytes = line.as_bytes();
	let before = found.start().checked_sub(1).and_then(|at| bytes.get(at));
	let after = bytes.get(found.end());
	if is_version_part(before, false) || is_version_part(after, true) {
		return false;
	}
	if after == Some(&b'.') && bytes.get(found.end() + 1).is_some_and(u8::is_ascii_digit) {
		return false;
	}
	let octets: Vec<u16> = found.as_str().split('.').filter_map(|part| part.parse().ok()).collect();
	octets.len() == 4 && octets.iter().all(|octet| *octet <= 255) && octets[0] != 127 && octets.iter().any(|o| *o != 0)
}

fn public_ipv6(candidate: &str) -> bool {
	Ipv6Addr::from_str(candidate).is_ok_and(|address| !address.is_loopback() && !address.is_unspecified())
}

pub(super) fn redact_line(line: &str, counts: &mut RedactionCounts) -> String {
	let mut text = line.to_owned();
	let mut secrets = 0;
	for (pattern, replacement) in [
		(&*URL_CREDENTIALS, "${1}<redacted>@"),
		(&*SECRET_PAIR, "${1}<redacted>"),
		(&*SECRET_ARGUMENT, "${1}<redacted>"),
		(&*BEARER, "${1} <redacted>"),
		(&*KNOWN_TOKEN, "<redacted>"),
	] {
		if pattern.is_match(&text) {
			secrets += pattern.find_iter(&text).count() as u32;
			text = pattern.replace_all(&text, replacement).into_owned();
		}
	}
	counts.secrets += secrets;

	if text.contains('@') && EMAIL.is_match(&text) {
		counts.emails += EMAIL.find_iter(&text).count() as u32;
		text = EMAIL.replace_all(&text, "<email>").into_owned();
	}

	if text.contains('.') {
		let source = text.clone();
		let mut found = 0;
		text = IPV4
			.replace_all(&source, |captures: &Captures| {
				let matched = captures.get(0).expect("whole match");
				if public_ipv4(&source, &matched) {
					found += 1;
					"<ip>".to_owned()
				} else {
					matched.as_str().to_owned()
				}
			})
			.into_owned();
		counts.ip_addresses += found;
	}

	if text.matches(':').count() >= 2 {
		let mut found = 0;
		text = IPV6
			.replace_all(&text, |captures: &Captures| {
				let candidate = &captures[0];
				if public_ipv6(candidate) {
					found += 1;
					"<ip>".to_owned()
				} else {
					candidate.to_owned()
				}
			})
			.into_owned();
		counts.ip_addresses += found;
	}

	if HOME_DIRECTORY.is_match(&text) {
		counts.user_folders += HOME_DIRECTORY.find_iter(&text).count() as u32;
		text = HOME_DIRECTORY.replace_all(&text, "${1}<user>").into_owned();
	}
	text
}

#[cfg(test)]
mod tests {
	use super::{RedactionCounts, redact_line};

	fn redact(line: &str) -> String {
		redact_line(line, &mut RedactionCounts::default())
	}

	#[test]
	fn hides_player_addresses_and_keeps_ports() {
		assert_eq!(
			redact("Steve[/203.0.113.7:51234] logged in with entity id 12 at (1.5, 64.0, 2.5)"),
			"Steve[/<ip>:51234] logged in with entity id 12 at (1.5, 64.0, 2.5)"
		);
		assert_eq!(redact("loading forge-47.2.0.1.jar"), "loading forge-47.2.0.1.jar");
		assert_eq!(redact("Starting on 127.0.0.1:25565 and 0.0.0.0"), "Starting on 127.0.0.1:25565 and 0.0.0.0");
		assert_eq!(redact("connection from 10.0.0.12."), "connection from <ip>.");
		assert_eq!(redact("not an address 999.1.1.1"), "not an address 999.1.1.1");
	}

	#[test]
	fn hides_ipv6_but_not_timestamps() {
		assert_eq!(redact("[12:34:56] [Server thread/INFO]: ok"), "[12:34:56] [Server thread/INFO]: ok");
		assert_eq!(redact("peer /[2001:db8:85a3::8a2e:370:7334]:25565"), "peer /[<ip>]:25565");
		assert_eq!(redact("loopback ::1 and fe80::1ff:fe23:4567:890a"), "loopback ::1 and <ip>");
	}

	#[test]
	fn hides_secrets() {
		assert_eq!(redact("rcon.password=hunter2"), "rcon.password=<redacted>");
		assert_eq!(redact(r#"{"accessToken": "abc.def", "name": "Steve"}"#), r#"{"accessToken": <redacted>, "name": "Steve"}"#);
		assert_eq!(redact("Authorization: Bearer abcdefghijkl1234"), "Authorization: Bearer <redacted>");
		assert_eq!(redact("java -jar x.jar --accessToken eyJxxxxxxxxxx --username Steve"), "java -jar x.jar --accessToken <redacted> --username Steve");
		assert_eq!(redact("fetch https://bot:s3cret@example.com/x"), "fetch https://<redacted>@example.com/x");
		assert_eq!(
			redact("hook https://discord.com/api/webhooks/123456789/AbC-dEf_123"),
			"hook <redacted>"
		);
		assert_eq!(redact("key ghp_abcdefghijklmnopqrstuvwxyz0123456789"), "key <redacted>");
		assert_eq!(redact("at org.foo.Bar.run(Bar.java:12)"), "at org.foo.Bar.run(Bar.java:12)");
	}

	#[test]
	fn hides_emails_and_user_folders() {
		assert_eq!(redact("contact admin@example.com now"), "contact <email> now");
		assert_eq!(redact("loaded /home/drew/servers/a/mods"), "loaded /home/<user>/servers/a/mods");
		assert_eq!(redact(r"loaded C:\Users\Drew\AppData\x"), r"loaded C:\Users\<user>\AppData\x");
		assert_eq!(redact("net.minecraft.Foo@1a2b3c"), "net.minecraft.Foo@1a2b3c");
	}

	#[test]
	fn counts_each_kind() {
		let mut counts = RedactionCounts::default();
		redact_line("a@b.co from 1.2.3.4 password=x /home/me", &mut counts);
		assert_eq!(counts, RedactionCounts { ip_addresses: 1, emails: 1, secrets: 1, user_folders: 1 });
		assert_eq!(counts.total(), 4);
	}
}
