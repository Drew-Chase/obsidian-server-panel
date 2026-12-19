use super::*;

fn request(version: Version, headers: &[(&str, &str)]) -> Request<()> {
	let mut builder = Request::builder().uri("/ws").version(version);
	for (name, value) in headers {
		builder = builder.header(*name, *value);
	}
	builder.body(()).unwrap()
}

#[test]
fn authority_comes_from_the_uri_before_host() {
	let h1 = request(Version::HTTP_11, &[("host", "drew.example.com:443")]);
	assert_eq!(request_authority(&h1).unwrap().as_str(), "drew.example.com:443");
	let absolute = Request::builder().uri("https://drew.example.com/x").header("host", "other.example.com").body(()).unwrap();
	assert_eq!(request_authority(&absolute).unwrap().host(), "drew.example.com");
	assert!(request_authority(&request(Version::HTTP_11, &[])).is_none());
	assert!(request_authority(&request(Version::HTTP_11, &[("host", "user@drew.example.com")])).is_none());
}

#[test]
fn only_http11_upgrade_requests_upgrade() {
	let headers = [("connection", "keep-alive, Upgrade"), ("upgrade", "websocket")];
	assert_eq!(upgrade_protocol(&request(Version::HTTP_11, &headers)).unwrap(), "websocket");
	assert!(upgrade_protocol(&request(Version::HTTP_10, &headers)).is_none());
	assert!(upgrade_protocol(&request(Version::HTTP_11, &[("upgrade", "websocket")])).is_none());
	assert!(upgrade_protocol(&request(Version::HTTP_11, &[("connection", "upgrade")])).is_none());
}

#[test]
fn client_forwarding_claims_are_replaced() {
	let mut headers = request(
		Version::HTTP_11,
		&[
			("host", "drew.example.com"),
			("x-forwarded-for", "1.2.3.4"),
			("x-forwarded-proto", "http"),
			("x-forwarded-host", "evil.example.com"),
			("forwarded", "for=1.2.3.4;host=evil.example.com"),
			("x-real-ip", "1.2.3.4"),
			("connection", "keep-alive, x-secret"),
			("x-secret", "drop me"),
			("keep-alive", "timeout=5"),
			("te", "trailers"),
			("accept", "text/html"),
		],
	)
	.into_parts()
	.0
	.headers;
	let authority: Authority = "drew.example.com".parse().unwrap();
	for_backend(&mut headers, &authority, "::ffff:203.0.113.9".parse().unwrap(), None);
	assert_eq!(headers["x-forwarded-for"], "203.0.113.9");
	assert_eq!(headers["x-forwarded-proto"], "https");
	assert_eq!(headers["x-forwarded-host"], "drew.example.com");
	assert_eq!(headers["host"], "drew.example.com");
	assert_eq!(headers["accept"], "text/html");
	for gone in ["forwarded", "x-real-ip", "connection", "x-secret", "keep-alive", "te", "upgrade"] {
		assert!(!headers.contains_key(gone), "{gone}");
	}
	assert_eq!(headers.get_all("x-forwarded-for").iter().count(), 1);
}

#[test]
fn upgrades_keep_their_connection_headers() {
	let mut headers = request(Version::HTTP_11, &[("connection", "Upgrade"), ("upgrade", "websocket")]).into_parts().0.headers;
	let authority: Authority = "drew.example.com".parse().unwrap();
	for_backend(&mut headers, &authority, "203.0.113.9".parse().unwrap(), Some(HeaderValue::from_static("websocket")));
	assert_eq!(headers["connection"], "upgrade");
	assert_eq!(headers["upgrade"], "websocket");
}

#[test]
fn split_cookies_are_joined() {
	let mut headers = HeaderMap::new();
	headers.append(COOKIE, HeaderValue::from_static("a=1"));
	headers.append(COOKIE, HeaderValue::from_static("b=2"));
	join_cookies(&mut headers);
	assert_eq!(headers.get_all(COOKIE).iter().collect::<Vec<_>>(), ["a=1; b=2"]);
}
