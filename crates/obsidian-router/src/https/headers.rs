use std::net::IpAddr;

use http::header::{CONNECTION, COOKIE, FORWARDED, HOST, PROXY_AUTHENTICATE, PROXY_AUTHORIZATION, TE, TRAILER, TRANSFER_ENCODING, UPGRADE};
use http::uri::Authority;
use http::{HeaderMap, HeaderName, HeaderValue, Request, Version};

pub(crate) const X_FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
pub(crate) const X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");
pub(crate) const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");
const X_REAL_IP: HeaderName = HeaderName::from_static("x-real-ip");
const KEEP_ALIVE: HeaderName = HeaderName::from_static("keep-alive");
const PROXY_CONNECTION: HeaderName = HeaderName::from_static("proxy-connection");

const HOP_BY_HOP: [HeaderName; 8] =
	[CONNECTION, KEEP_ALIVE, PROXY_CONNECTION, PROXY_AUTHENTICATE, PROXY_AUTHORIZATION, TE, TRAILER, TRANSFER_ENCODING];

/// The edge is the first proxy, so whatever a client claims about earlier hops is dropped.
const CLIENT_FORWARDING: [HeaderName; 5] = [FORWARDED, X_FORWARDED_FOR, X_FORWARDED_PROTO, X_FORWARDED_HOST, X_REAL_IP];

/// The host a request is for: the URI's authority (HTTP/2, or an absolute-form request line), else `Host`.
pub(crate) fn request_authority<B>(request: &Request<B>) -> Option<Authority> {
	let authority = match request.uri().authority() {
		Some(authority) => authority.clone(),
		None => request.headers().get(HOST)?.to_str().ok()?.parse().ok()?,
	};
	(!authority.as_str().contains('@')).then_some(authority)
}

/// The protocol of an HTTP/1.1 upgrade request, such as `websocket`.
pub(crate) fn upgrade_protocol<B>(request: &Request<B>) -> Option<HeaderValue> {
	if request.version() != Version::HTTP_11 || !connection_has(request.headers(), "upgrade") {
		return None;
	}
	request.headers().get(UPGRADE).cloned()
}

fn connection_has(headers: &HeaderMap, token: &str) -> bool {
	connection_tokens(headers).any(|listed| listed.eq_ignore_ascii_case(token))
}

fn connection_tokens(headers: &HeaderMap) -> impl Iterator<Item = &str> {
	headers
		.get_all(CONNECTION)
		.iter()
		.filter_map(|value| value.to_str().ok())
		.flat_map(|value| value.split(','))
		.map(str::trim)
		.filter(|token| !token.is_empty())
}

/// Removes the headers that describe one connection, including those `Connection` names.
pub(crate) fn strip_hop_by_hop(headers: &mut HeaderMap) {
	let named: Vec<HeaderName> = connection_tokens(headers).filter_map(|token| HeaderName::from_bytes(token.as_bytes()).ok()).collect();
	for name in named.iter().chain(&HOP_BY_HOP) {
		headers.remove(name);
	}
	headers.remove(UPGRADE);
}

/// Rewrites a client's headers for the panel behind the edge.
pub(crate) fn for_backend(headers: &mut HeaderMap, authority: &Authority, client: IpAddr, upgrade: Option<HeaderValue>) {
	strip_hop_by_hop(headers);
	for name in &CLIENT_FORWARDING {
		headers.remove(name);
	}
	join_cookies(headers);
	if let Ok(host) = HeaderValue::from_str(authority.as_str()) {
		headers.insert(HOST, host.clone());
		headers.insert(X_FORWARDED_HOST, host);
	}
	if let Ok(client) = HeaderValue::from_str(&client.to_canonical().to_string()) {
		headers.insert(X_FORWARDED_FOR, client);
	}
	headers.insert(X_FORWARDED_PROTO, HeaderValue::from_static("https"));
	if let Some(protocol) = upgrade {
		headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
		headers.insert(UPGRADE, protocol);
	}
}

/// HTTP/2 clients may split `Cookie` into one header per pair, which HTTP/1.1 does not allow.
fn join_cookies(headers: &mut HeaderMap) {
	if headers.get_all(COOKIE).iter().nth(1).is_none() {
		return;
	}
	let joined = headers.get_all(COOKIE).iter().map(HeaderValue::as_bytes).collect::<Vec<_>>().join(&b"; "[..]);
	if let Ok(value) = HeaderValue::from_bytes(&joined) {
		headers.insert(COOKIE, value);
	}
}

#[cfg(test)]
#[path = "headers_tests.rs"]
mod tests;
