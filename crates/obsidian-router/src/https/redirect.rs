use std::convert::Infallible;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use http::header::LOCATION;
use http::uri::Authority;
use http::{HeaderValue, Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use super::headers::request_authority;
use super::{ProxyBody, text};
use crate::accept::accept_loop;
use crate::limit::{ConnectionLimiter, Limits};

const CHALLENGE_PREFIX: &str = "/.well-known/acme-challenge/";
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);

/// Answers ACME HTTP-01 challenges on port 80 while an order is pending.
pub trait ChallengeResponder: Send + Sync + 'static {
	/// The key authorization for `token` on `host`, or `None` when no such challenge is pending.
	fn key_authorization(&self, host: &str, token: &str) -> Option<String>;
}

/// The plain-HTTP listener: ACME HTTP-01 challenges when a responder is set, and a permanent
/// redirect to HTTPS for everything else.
#[derive(Clone)]
pub struct HttpRedirect(Arc<Inner>);

struct Inner {
	https_port: u16,
	challenges: Option<Arc<dyn ChallengeResponder>>,
	limiter: ConnectionLimiter,
	server: http1::Builder,
}

impl HttpRedirect {
	pub fn new(https_port: u16, limits: Limits, challenges: Option<Arc<dyn ChallengeResponder>>) -> Self {
		let mut server = http1::Builder::new();
		server.timer(TokioTimer::new()).header_read_timeout(HEADER_TIMEOUT);
		Self(Arc::new(Inner { https_port, challenges, limiter: ConnectionLimiter::new(limits), server }))
	}

	pub async fn serve(&self, listener: TcpListener, shutdown: CancellationToken) {
		accept_loop(&listener, &shutdown, &self.0.limiter, "HTTP", |stream, peer, slot| {
			let inner = Arc::clone(&self.0);
			tokio::spawn(async move {
				let _slot = slot;
				let service = service_fn(|request| {
					let response = inner.answer(&request);
					async move { Ok::<_, Infallible>(response) }
				});
				if let Err(error) = inner.server.serve_connection(TokioIo::new(stream), service).await {
					tracing::debug!(%error, %peer, "an HTTP connection ended with an error");
				}
			});
		})
		.await;
	}
}

impl Inner {
	fn answer(&self, request: &Request<Incoming>) -> Response<ProxyBody> {
		let Some(authority) = request_authority(request) else {
			return text(StatusCode::BAD_REQUEST, "The request names no host.");
		};
		let path = request.uri().path();
		if let Some(token) = path.strip_prefix(CHALLENGE_PREFIX) {
			return self.challenge(authority.host(), token);
		}
		let target = format!("https://{}{}", https_authority(&authority, self.https_port), request.uri().path_and_query().map_or("/", |pq| pq.as_str()));
		let Ok(location) = HeaderValue::from_str(&target) else {
			return text(StatusCode::BAD_REQUEST, "The request target is not valid.");
		};
		let mut response = text(StatusCode::PERMANENT_REDIRECT, "Moved to HTTPS.");
		response.headers_mut().insert(LOCATION, location);
		response
	}

	fn challenge(&self, host: &str, token: &str) -> Response<ProxyBody> {
		let answer = self.challenges.as_ref().and_then(|challenges| challenges.key_authorization(host, token));
		match answer {
			Some(key_authorization) => text(StatusCode::OK, key_authorization),
			None => text(StatusCode::NOT_FOUND, "No such challenge."),
		}
	}
}

fn https_authority(authority: &Authority, https_port: u16) -> String {
	if https_port == 443 { authority.host().to_owned() } else { format!("{}:{https_port}", authority.host()) }
}

impl fmt::Debug for HttpRedirect {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("HttpRedirect").field("https_port", &self.0.https_port).field("challenges", &self.0.challenges.is_some()).finish()
	}
}
