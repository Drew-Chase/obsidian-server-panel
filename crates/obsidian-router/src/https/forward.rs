use std::net::SocketAddr;
use std::sync::Arc;

use http::header::UPGRADE;
use http::uri::{Authority, PathAndQuery, Scheme};
use http::{HeaderValue, Method, Request, Response, StatusCode, Uri, Version};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;

use super::headers::{for_backend, request_authority, strip_hop_by_hop, upgrade_protocol};
use super::{Inner, ProxyBody, text};
use crate::limit::ConnectionSlot;
use crate::splice::splice;

impl Inner {
	pub(super) async fn proxy(&self, mut request: Request<Incoming>, peer: SocketAddr, slot: Arc<ConnectionSlot>) -> Response<ProxyBody> {
		if request.method() == Method::CONNECT {
			return text(StatusCode::METHOD_NOT_ALLOWED, "This is not a forward proxy.");
		}
		let Some(authority) = request_authority(&request) else {
			return text(StatusCode::BAD_REQUEST, "The request names no host.");
		};
		let Some(backend) = self.routes.load().panel(authority.host()) else {
			return text(StatusCode::NOT_FOUND, "No panel at this address.");
		};
		let upgrade = upgrade_protocol(&request);
		let client_upgrade = upgrade.is_some().then(|| hyper::upgrade::on(&mut request));
		let Some(request) = to_backend(request, backend, &authority, peer, upgrade) else {
			return text(StatusCode::BAD_REQUEST, "The request target is not valid.");
		};
		let mut response = match self.client.request(request).await {
			Ok(response) => response,
			Err(error) => {
				tracing::debug!(%error, %backend, host = authority.host(), "a panel did not answer");
				return text(StatusCode::BAD_GATEWAY, "The panel is not responding.");
			}
		};
		if response.status() == StatusCode::SWITCHING_PROTOCOLS {
			let Some(client_upgrade) = client_upgrade else {
				return text(StatusCode::BAD_GATEWAY, "The panel switched protocols without being asked.");
			};
			let protocol = response.headers().get(UPGRADE).cloned();
			tokio::spawn(tunnel(client_upgrade, hyper::upgrade::on(&mut response), slot));
			let (mut parts, _) = response.into_parts();
			strip_hop_by_hop(&mut parts.headers);
			parts.headers.insert(http::header::CONNECTION, HeaderValue::from_static("upgrade"));
			if let Some(protocol) = protocol {
				parts.headers.insert(UPGRADE, protocol);
			}
			return Response::from_parts(parts, http_body_util::Empty::new().map_err(|never| match never {}).boxed());
		}
		let (mut parts, body) = response.into_parts();
		strip_hop_by_hop(&mut parts.headers);
		Response::from_parts(parts, body.boxed())
	}
}

fn to_backend(
	request: Request<Incoming>,
	backend: SocketAddr,
	authority: &Authority,
	peer: SocketAddr,
	upgrade: Option<HeaderValue>,
) -> Option<Request<Incoming>> {
	let (mut parts, body) = request.into_parts();
	let path = parts.uri.path_and_query().cloned().unwrap_or_else(|| PathAndQuery::from_static("/"));
	parts.uri = Uri::builder().scheme(Scheme::HTTP).authority(backend.to_string()).path_and_query(path).build().ok()?;
	parts.version = Version::HTTP_11;
	for_backend(&mut parts.headers, authority, peer.ip(), upgrade);
	Some(Request::from_parts(parts, body))
}

/// Joins the two upgraded connections once both sides have switched protocols. The slot keeps
/// the client counted for as long as the tunnel stays open.
async fn tunnel(client: OnUpgrade, backend: OnUpgrade, slot: Arc<ConnectionSlot>) {
	let _slot = slot;
	match tokio::join!(client, backend) {
		(Ok(client), Ok(backend)) => {
			let (client_read, client_write) = tokio::io::split(TokioIo::new(client));
			let (backend_read, backend_write) = tokio::io::split(TokioIo::new(backend));
			splice(client_read, client_write, backend_read, backend_write).await;
		}
		(Err(error), _) | (_, Err(error)) => tracing::debug!(%error, "a WebSocket upgrade did not complete"),
	}
}
