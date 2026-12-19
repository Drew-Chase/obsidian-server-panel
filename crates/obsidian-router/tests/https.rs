use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Full};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use obsidian_router::{
	CertResolver, ChallengeResponder, HttpRedirect, HttpsConfig, HttpsProxy, Limits, RouteTable, Routes, certified_key_from_pem,
	crypto_provider,
};
use rustls::RootCertStore;
use rustls::pki_types::{CertificateDer, ServerName};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(5);

struct Cert {
	pem: String,
	key_pem: String,
	der: CertificateDer<'static>,
}

fn self_signed() -> Cert {
	let generated = rcgen::generate_simple_self_signed(vec!["example.com".to_owned(), "*.example.com".to_owned()]).unwrap();
	Cert { pem: generated.cert.pem(), key_pem: generated.signing_key.serialize_pem(), der: generated.cert.der().clone() }
}

fn resolver(cert: &Cert) -> CertResolver {
	let resolver = CertResolver::default();
	resolver.set(certified_key_from_pem(cert.pem.as_bytes(), cert.key_pem.as_bytes()).unwrap());
	resolver
}

/// A panel stand-in: it answers with the request it received as JSON, and echoes bytes after a
/// WebSocket upgrade.
async fn panel_backend() -> SocketAddr {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = listener.local_addr().unwrap();
	tokio::spawn(async move {
		while let Ok((stream, _)) = listener.accept().await {
			tokio::spawn(async move {
				let service = service_fn(|request: Request<Incoming>| async move { Ok::<_, Infallible>(answer(request).await) });
				let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), service).with_upgrades().await;
			});
		}
	});
	addr
}

async fn answer(mut request: Request<Incoming>) -> Response<Full<Bytes>> {
	if request.headers().get("upgrade").is_some_and(|value| value == "websocket") {
		let upgrade = hyper::upgrade::on(&mut request);
		tokio::spawn(async move {
			let mut upgraded = TokioIo::new(upgrade.await.unwrap());
			let mut buffer = [0u8; 64];
			while let Ok(read) = upgraded.read(&mut buffer).await {
				if read == 0 || upgraded.write_all(&buffer[..read]).await.is_err() {
					break;
				}
			}
		});
		return Response::builder()
			.status(StatusCode::SWITCHING_PROTOCOLS)
			.header("connection", "upgrade")
			.header("upgrade", "websocket")
			.body(Full::default())
			.unwrap();
	}
	let headers: serde_json::Map<String, Value> = request
		.headers()
		.keys()
		.map(|name| {
			let values: Vec<&str> = request.headers().get_all(name).iter().map(|value| value.to_str().unwrap()).collect();
			(name.as_str().to_owned(), Value::from(values.join(", ")))
		})
		.collect();
	let body = request.into_body().collect().await.unwrap().to_bytes();
	let echo = json!({ "headers": headers, "body": String::from_utf8_lossy(&body) });
	Response::new(Full::new(Bytes::from(echo.to_string())))
}

fn routes(panel: SocketAddr) -> Routes {
	let mut builder = RouteTable::builder();
	builder.panel("drew.example.com", panel);
	Routes::new(builder.build())
}

async fn start(routes: Routes, certs: CertResolver) -> (SocketAddr, CancellationToken) {
	start_with(routes, certs, HttpsConfig::default()).await
}

async fn start_with(routes: Routes, certs: CertResolver, config: HttpsConfig) -> (SocketAddr, CancellationToken) {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = listener.local_addr().unwrap();
	let proxy = HttpsProxy::new(routes, certs, config).unwrap();
	let shutdown = CancellationToken::new();
	let token = shutdown.clone();
	tokio::spawn(async move { proxy.serve(listener, token).await });
	(addr, shutdown)
}

async fn connect(proxy: SocketAddr, host: &str, trusted: &[&Cert], alpn: &[&[u8]]) -> std::io::Result<TlsStream<TcpStream>> {
	let mut roots = RootCertStore::empty();
	for cert in trusted {
		roots.add(cert.der.clone()).unwrap();
	}
	let mut config = rustls::ClientConfig::builder_with_provider(crypto_provider())
		.with_safe_default_protocol_versions()
		.unwrap()
		.with_root_certificates(roots)
		.with_no_client_auth();
	config.alpn_protocols = alpn.iter().map(|protocol| protocol.to_vec()).collect();
	let stream = TcpStream::connect(proxy).await?;
	TlsConnector::from(Arc::new(config)).connect(ServerName::try_from(host.to_owned()).unwrap(), stream).await
}

async fn send_h1(tls: TlsStream<TcpStream>, request: Request<Full<Bytes>>) -> (StatusCode, Bytes) {
	let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(tls)).await.unwrap();
	tokio::spawn(connection);
	let response = tokio::time::timeout(WAIT, sender.send_request(request)).await.unwrap().unwrap();
	let status = response.status();
	(status, response.into_body().collect().await.unwrap().to_bytes())
}

#[tokio::test]
async fn requests_reach_the_panel_with_forwarding_headers() {
	let cert = self_signed();
	let (proxy, _shutdown) = start(routes(panel_backend().await), resolver(&cert)).await;
	let tls = connect(proxy, "drew.example.com", &[&cert], &[b"http/1.1"]).await.unwrap();
	let request = Request::post("/api/v1/login?next=%2F")
		.header("host", "drew.example.com")
		.header("x-forwarded-for", "6.6.6.6")
		.header("forwarded", "for=6.6.6.6")
		.body(Full::new(Bytes::from_static(b"{\"user\":\"drew\"}")))
		.unwrap();
	let (status, body) = send_h1(tls, request).await;
	assert_eq!(status, StatusCode::OK);
	let echo: Value = serde_json::from_slice(&body).unwrap();
	assert_eq!(echo["headers"]["host"], "drew.example.com");
	assert_eq!(echo["headers"]["x-forwarded-for"], "127.0.0.1");
	assert_eq!(echo["headers"]["x-forwarded-proto"], "https");
	assert!(echo["headers"].get("forwarded").is_none());
	assert_eq!(echo["body"], "{\"user\":\"drew\"}");
}

#[tokio::test]
async fn http2_clients_are_forwarded_as_http1_with_a_host() {
	let cert = self_signed();
	let (proxy, _shutdown) = start(routes(panel_backend().await), resolver(&cert)).await;
	let tls = connect(proxy, "drew.example.com", &[&cert], &[b"h2"]).await.unwrap();
	assert_eq!(tls.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
	let (mut sender, connection) = hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(tls)).await.unwrap();
	tokio::spawn(connection);
	let request = Request::get("https://drew.example.com/api/v1/health")
		.header("cookie", "a=1")
		.header("cookie", "b=2")
		.body(Empty::<Bytes>::new())
		.unwrap();
	let response = tokio::time::timeout(WAIT, sender.send_request(request)).await.unwrap().unwrap();
	assert_eq!(response.status(), StatusCode::OK);
	let echo: Value = serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap();
	assert_eq!(echo["headers"]["host"], "drew.example.com");
	assert_eq!(echo["headers"]["cookie"], "a=1; b=2");
}

#[tokio::test]
async fn unknown_hosts_and_dead_panels_get_errors() {
	let cert = self_signed();
	let dead = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap();
	let mut builder = RouteTable::builder();
	builder.panel("down.example.com", dead);
	let (proxy, _shutdown) = start(Routes::new(builder.build()), resolver(&cert)).await;

	let tls = connect(proxy, "nobody.example.com", &[&cert], &[]).await.unwrap();
	let request = Request::get("/").header("host", "nobody.example.com").body(Full::default()).unwrap();
	assert_eq!(send_h1(tls, request).await.0, StatusCode::NOT_FOUND);

	let tls = connect(proxy, "down.example.com", &[&cert], &[]).await.unwrap();
	let request = Request::get("/").header("host", "down.example.com").body(Full::default()).unwrap();
	assert_eq!(send_h1(tls, request).await.0, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn websockets_pass_through() {
	let cert = self_signed();
	let routes = routes(panel_backend().await);
	let (proxy, _shutdown) = start(routes.clone(), resolver(&cert)).await;
	let mut tls = connect(proxy, "drew.example.com", &[&cert], &[b"http/1.1"]).await.unwrap();
	tls.write_all(
		b"GET /api/v1/ws HTTP/1.1\r\nHost: drew.example.com\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
		Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
	)
	.await
	.unwrap();
	let mut head = Vec::new();
	while !head.ends_with(b"\r\n\r\n") {
		head.push(tokio::time::timeout(WAIT, tls.read_u8()).await.unwrap().unwrap());
	}
	let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
	assert!(head.starts_with("http/1.1 101"), "{head}");
	assert!(head.contains("upgrade: websocket"), "{head}");

	routes.store(RouteTable::default());
	for message in [&b"hello"[..], b"still open after the swap"] {
		tls.write_all(message).await.unwrap();
		let mut echoed = vec![0; message.len()];
		tokio::time::timeout(WAIT, tls.read_exact(&mut echoed)).await.unwrap().unwrap();
		assert_eq!(echoed, message);
	}
}

#[tokio::test]
async fn certificates_swap_without_a_restart() {
	let first = self_signed();
	let second = self_signed();
	let certs = resolver(&first);
	let (proxy, _shutdown) = start(routes(panel_backend().await), certs.clone()).await;

	let peer_cert = |tls: &TlsStream<TcpStream>| tls.get_ref().1.peer_certificates().unwrap()[0].clone();
	let tls = connect(proxy, "drew.example.com", &[&first, &second], &[]).await.unwrap();
	assert_eq!(peer_cert(&tls), first.der);

	certs.set(certified_key_from_pem(second.pem.as_bytes(), second.key_pem.as_bytes()).unwrap());
	let tls = connect(proxy, "drew.example.com", &[&first, &second], &[]).await.unwrap();
	assert_eq!(peer_cert(&tls), second.der);

	certs.clear();
	assert!(connect(proxy, "drew.example.com", &[&first, &second], &[]).await.is_err());
}

#[test]
fn mismatched_keys_are_refused() {
	let first = self_signed();
	let second = self_signed();
	assert!(certified_key_from_pem(first.pem.as_bytes(), second.key_pem.as_bytes()).is_err());
	assert!(certified_key_from_pem(b"", first.key_pem.as_bytes()).is_err());
}

struct OneChallenge;

impl ChallengeResponder for OneChallenge {
	fn key_authorization(&self, host: &str, token: &str) -> Option<String> {
		(host == "drew.example.com" && token == "abc").then(|| "abc.thumbprint".to_owned())
	}
}

async fn plain_get(addr: SocketAddr, host: &str, path: &str) -> Response<Incoming> {
	let stream = TcpStream::connect(addr).await.unwrap();
	let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.unwrap();
	tokio::spawn(connection);
	let request = Request::get(path).header("host", host).body(Empty::<Bytes>::new()).unwrap();
	tokio::time::timeout(WAIT, sender.send_request(request)).await.unwrap().unwrap()
}

async fn start_redirect(https_port: u16) -> SocketAddr {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = listener.local_addr().unwrap();
	let redirect = HttpRedirect::new(https_port, Limits { per_ip: 8, total: 64 }, Some(Arc::new(OneChallenge)));
	tokio::spawn(async move { redirect.serve(listener, CancellationToken::new()).await });
	addr
}

#[tokio::test]
async fn plain_http_redirects_and_answers_challenges() {
	let redirect = start_redirect(443).await;
	let response = plain_get(redirect, "drew.example.com:80", "/servers?tab=console").await;
	assert_eq!(response.status(), StatusCode::PERMANENT_REDIRECT);
	assert_eq!(response.headers()["location"], "https://drew.example.com/servers?tab=console");

	let response = plain_get(redirect, "drew.example.com", "/.well-known/acme-challenge/abc").await;
	assert_eq!(response.status(), StatusCode::OK);
	assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "abc.thumbprint");
	let response = plain_get(redirect, "drew.example.com", "/.well-known/acme-challenge/other").await;
	assert_eq!(response.status(), StatusCode::NOT_FOUND);

	let custom = start_redirect(8443).await;
	let response = plain_get(custom, "drew.example.com", "/").await;
	assert_eq!(response.headers()["location"], "https://drew.example.com:8443/");
}

#[tokio::test]
async fn silent_clients_are_closed_after_the_header_timeout() {
	let cert = self_signed();
	let config = HttpsConfig { header_timeout: Duration::from_millis(200), ..HttpsConfig::default() };
	let (proxy, _shutdown) = start_with(routes(panel_backend().await), resolver(&cert), config).await;
	for alpn in [&[][..], &[&b"http/1.1"[..]][..]] {
		let mut tls = connect(proxy, "drew.example.com", &[&cert], alpn).await.unwrap();
		let mut byte = [0u8; 1];
		let read = tokio::time::timeout(WAIT, tls.read(&mut byte)).await.expect("the proxy closed the silent connection in time");
		assert!(!matches!(read, Ok(1..)), "{read:?}");
	}
}
