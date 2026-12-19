use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use obsidian_common::{CommonError, Result};
use reqwest::Url;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::Host;

use crate::model::MAX_URL_CHARS;

const PRIVATE_MESSAGE: &str = "this address is on a private network; only administrators can send webhooks there";

pub fn parse_target(raw: &str) -> Result<Url> {
	let raw = raw.trim();
	if raw.is_empty() {
		return Err(CommonError::Invalid("enter the webhook address".into()));
	}
	if raw.chars().count() > MAX_URL_CHARS {
		return Err(CommonError::Invalid(format!("the address is longer than {MAX_URL_CHARS} characters")));
	}
	let url = Url::parse(raw).map_err(|error| CommonError::Invalid(format!("the address is not a valid URL: {error}")))?;
	if !matches!(url.scheme(), "https" | "http") {
		return Err(CommonError::Invalid("the address must start with https:// or http://".into()));
	}
	if url.host_str().is_none_or(str::is_empty) {
		return Err(CommonError::Invalid("the address has no host".into()));
	}
	Ok(url)
}

/// Checked when a member who is not an administrator saves an address, so they get a clear answer instead of failed deliveries.
pub async fn ensure_public(url: &Url) -> Result<()> {
	match url.host() {
		Some(Host::Ipv4(ip)) => public_or_refuse(IpAddr::V4(ip)),
		Some(Host::Ipv6(ip)) => public_or_refuse(IpAddr::V6(ip)),
		Some(Host::Domain(domain)) => {
			let port = url.port_or_known_default().unwrap_or(443);
			let addrs: Vec<SocketAddr> = tokio::net::lookup_host((domain, port))
				.await
				.map_err(|error| CommonError::Invalid(format!("could not look up {domain}: {error}")))?
				.collect();
			if addrs.is_empty() {
				return Err(CommonError::Invalid(format!("{domain} has no addresses")));
			}
			addrs.iter().try_for_each(|addr| public_or_refuse(addr.ip()))
		}
		None => Err(CommonError::Invalid("the address has no host".into())),
	}
}

/// Hosts written as an address skip the resolver, so senders check them here before connecting.
pub fn literal_is_public(url: &Url) -> bool {
	match url.host() {
		Some(Host::Ipv4(ip)) => is_public(IpAddr::V4(ip)),
		Some(Host::Ipv6(ip)) => is_public(IpAddr::V6(ip)),
		_ => true,
	}
}

fn public_or_refuse(ip: IpAddr) -> Result<()> {
	if is_public(ip) { Ok(()) } else { Err(CommonError::Forbidden(PRIVATE_MESSAGE.into())) }
}

#[derive(Debug)]
pub struct Blocked(String);

impl std::fmt::Display for Blocked {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		write!(f, "{} resolves only to private addresses", self.0)
	}
}

impl std::error::Error for Blocked {}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// Resolves names and drops every private address, so a name cannot be pointed at the local network after it was saved.
#[derive(Debug, Default)]
pub struct PublicOnly;

impl Resolve for PublicOnly {
	fn resolve(&self, name: Name) -> Resolving {
		let host = name.as_str().to_owned();
		Box::pin(async move {
			let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0)).await?.filter(|addr| is_public(addr.ip())).collect();
			if addrs.is_empty() {
				return Err(Box::new(Blocked(host)) as BoxError);
			}
			Ok(Box::new(addrs.into_iter()) as Addrs)
		})
	}
}

pub fn is_public(ip: IpAddr) -> bool {
	match ip {
		IpAddr::V4(ip) => is_public_v4(ip),
		IpAddr::V6(ip) => is_public_v6(ip),
	}
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
	let [a, b, c, _] = ip.octets();
	!(a == 0
		|| ip.is_loopback()
		|| ip.is_private()
		|| ip.is_link_local()
		|| ip.is_broadcast()
		|| ip.is_documentation()
		|| ip.is_multicast()
		|| (a == 100 && (64..128).contains(&b))
		|| (a == 192 && b == 0 && c == 0)
		|| (a == 198 && (18..20).contains(&b))
		|| a >= 240)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
	if let Some(v4) = embedded_v4(ip) {
		return is_public_v4(v4);
	}
	let first = ip.segments()[0];
	!(ip.is_unspecified()
		|| ip.is_loopback()
		|| ip.is_multicast()
		|| (first & 0xfe00) == 0xfc00
		|| (first & 0xffc0) == 0xfe80
		|| (first & 0xffc0) == 0xfec0
		|| (first == 0x2001 && ip.segments()[1] == 0x0db8)
		|| (first == 0x2001 && ip.segments()[1] == 0))
}

/// IPv4-mapped, NAT64 and 6to4 addresses reach the IPv4 address inside them.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
	if let Some(v4) = ip.to_ipv4_mapped() {
		return Some(v4);
	}
	let segments = ip.segments();
	let octets = ip.octets();
	if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
		return Some(Ipv4Addr::new(octets[12], octets[13], octets[14], octets[15]));
	}
	if segments[0] == 0x2002 {
		return Some(Ipv4Addr::new(octets[2], octets[3], octets[4], octets[5]));
	}
	None
}

/// Shows where a webhook points without the token most services put in the last path segment or the query.
pub fn hint(url: &Url) -> String {
	let mut shown = format!("{}://{}", url.scheme(), url.host_str().unwrap_or_default());
	if let Some(port) = url.port() {
		shown.push_str(&format!(":{port}"));
	}
	let segments: Vec<&str> = url.path_segments().map(|segments| segments.filter(|s| !s.is_empty()).collect()).unwrap_or_default();
	for (index, segment) in segments.iter().enumerate() {
		shown.push('/');
		if index + 1 == segments.len() {
			shown.push_str("•••");
		} else if segment.chars().count() > 12 {
			shown.extend(segment.chars().take(6));
			shown.push('…');
		} else {
			shown.push_str(segment);
		}
	}
	shown
}

#[cfg(test)]
mod tests {
	use std::net::IpAddr;

	use super::{hint, is_public, parse_target};

	fn public(ip: &str) -> bool {
		is_public(ip.parse::<IpAddr>().expect("valid address"))
	}

	#[test]
	fn private_and_special_addresses_are_not_public() {
		for ip in [
			"127.0.0.1",
			"10.1.2.3",
			"172.16.0.1",
			"192.168.1.10",
			"169.254.169.254",
			"100.64.0.1",
			"0.0.0.0",
			"255.255.255.255",
			"224.0.0.1",
			"::1",
			"::",
			"fd00::1",
			"fe80::1",
			"::ffff:127.0.0.1",
			"::ffff:10.0.0.1",
			"64:ff9b::a00:1",
			"2002:c0a8:0101::1",
		] {
			assert!(!public(ip), "{ip} should be private");
		}
		for ip in ["1.1.1.1", "162.159.135.232", "2606:4700::6810:84e5", "::ffff:8.8.8.8"] {
			assert!(public(ip), "{ip} should be public");
		}
	}

	#[test]
	fn targets_need_http_and_a_host() {
		assert!(parse_target("https://discord.com/api/webhooks/1/abc").is_ok());
		assert!(parse_target("  http://example.com/hook ").is_ok());
		assert!(parse_target("ftp://example.com/hook").is_err());
		assert!(parse_target("file:///etc/passwd").is_err());
		assert!(parse_target("not a url").is_err());
		assert!(parse_target("").is_err());
	}

	#[test]
	fn hints_hide_the_token() {
		let discord = parse_target("https://discord.com/api/webhooks/123456789012345678/SECRETtokenVALUE").expect("valid");
		assert_eq!(hint(&discord), "https://discord.com/api/webhooks/123456…/•••");
		let teams = parse_target("https://prod.logic.azure.com:8443/workflows/abc/triggers?sig=SECRET").expect("valid");
		let shown = hint(&teams);
		assert_eq!(shown, "https://prod.logic.azure.com:8443/workflows/abc/•••");
		assert!(!shown.contains("SECRET"));
	}
}
