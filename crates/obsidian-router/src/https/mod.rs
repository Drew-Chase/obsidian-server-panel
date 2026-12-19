mod forward;
mod headers;
mod redirect;

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::service::service_fn;
use hyper::{Response, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

pub use self::redirect::{ChallengeResponder, HttpRedirect};
use crate::accept::accept_loop;
use crate::limit::{ConnectionLimiter, ConnectionSlot, Limits};
use crate::table::Routes;
use crate::tls::{CertResolver, TlsError, server_config};

type ProxyBody = BoxBody<Bytes, hyper::Error>;

/// Finds HTTP/2 clients that vanished, which TCP keepalive alone notices only after minutes.
const H2_PING_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpsConfig {
	pub tls_handshake_timeout: Duration,
	/// How long a connection may take to send a request's headers, and how long it may sit idle between requests.
	pub header_timeout: Duration,
	pub connect_timeout: Duration,
	pub limits: Limits,
}

impl Default for HttpsConfig {
	fn default() -> Self {
		Self {
			tls_handshake_timeout: Duration::from_secs(10),
			header_timeout: Duration::from_secs(30),
			connect_timeout: Duration::from_secs(5),
			limits: Limits { per_ip: 64, total: 8192 },
		}
	}
}

/// Terminates TLS for every account panel and forwards each request, WebSocket upgrades included,
/// to the panel its `Host` names. Clones share the routes, certificate and limits.
#[derive(Clone)]
pub struct HttpsProxy(Arc<Inner>);

struct Inner {
	routes: Routes,
	acceptor: TlsAcceptor,
	server: auto::Builder<TokioExecutor>,
	client: Client<HttpConnector, Incoming>,
	config: HttpsConfig,
	limiter: ConnectionLimiter,
}

impl HttpsProxy {
	pub fn new(routes: Routes, certs: CertResolver, config: HttpsConfig) -> Result<Self, TlsError> {
		let acceptor = TlsAcceptor::from(Arc::new(server_config(certs)?));
		let mut server = auto::Builder::new(TokioExecutor::new());
		server.http1().timer(TokioTimer::new()).header_read_timeout(config.header_timeout);
		server.http2().timer(TokioTimer::new()).keep_alive_interval(H2_PING_INTERVAL);
		let mut connector = HttpConnector::new();
		connector.set_connect_timeout(Some(config.connect_timeout));
		connector.set_nodelay(true);
		let client = Client::builder(TokioExecutor::new()).pool_timer(TokioTimer::new()).build(connector);
		Ok(Self(Arc::new(Inner { routes, acceptor, server, client, config, limiter: ConnectionLimiter::new(config.limits) })))
	}

	/// Accepts until `shutdown` fires. Connections already open keep running on their own tasks.
	pub async fn serve(&self, listener: TcpListener, shutdown: CancellationToken) {
		accept_loop(&listener, &shutdown, &self.0.limiter, "HTTPS", |stream, peer, slot| {
			tokio::spawn(Arc::clone(&self.0).connection(stream, peer, slot));
		})
		.await;
	}
}

impl Inner {
	async fn connection(self: Arc<Self>, stream: TcpStream, peer: SocketAddr, slot: ConnectionSlot) {
		let tls = match tokio::time::timeout(self.config.tls_handshake_timeout, self.acceptor.accept(stream)).await {
			Ok(Ok(tls)) => tls,
			Ok(Err(error)) => {
				tracing::debug!(%error, %peer, "a TLS handshake failed");
				return;
			}
			Err(_) => return,
		};
		let slot = Arc::new(slot);
		let inner = Arc::clone(&self);
		let service = service_fn(move |request| {
			let inner = Arc::clone(&inner);
			let slot = Arc::clone(&slot);
			async move { Ok::<_, Infallible>(inner.proxy(request, peer, slot).await) }
		});
		if let Err(error) = self.server.serve_connection_with_upgrades(TokioIo::new(tls), service).await {
			tracing::debug!(%error, %peer, "an HTTPS connection ended with an error");
		}
	}
}

fn text(status: StatusCode, body: impl Into<Bytes>) -> Response<ProxyBody> {
	let mut response = Response::new(Full::new(body.into()).map_err(|never| match never {}).boxed());
	*response.status_mut() = status;
	response.headers_mut().insert(hyper::header::CONTENT_TYPE, http::HeaderValue::from_static("text/plain; charset=utf-8"));
	response
}
