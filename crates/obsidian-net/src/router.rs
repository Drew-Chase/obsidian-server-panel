use std::fmt::Display;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use igd_next::aio::Gateway;
use igd_next::aio::tokio::{Tokio, search_gateway};
use igd_next::{AddPortError, GetExternalIpError, RemovePortError, RequestError, SearchOptions};
use obsidian_common::Result;
use tokio::sync::Mutex as AsyncMutex;

use crate::other;

const SEARCH_COOLDOWN: Duration = Duration::from_secs(30);
const EXTERNAL_IP_TTL: Duration = Duration::from_secs(30);

/// Whether a failed request means the router itself stopped answering, as opposed to the router refusing the
/// request. Only the former is worth a new search for the router.
pub trait RouterFailure: Display {
	fn router_unreachable(&self) -> bool;
}

fn transport_failure(error: &RequestError) -> bool {
	!matches!(
		error,
		RequestError::ErrorCode(..) | RequestError::UnsupportedAction(_) | RequestError::InvalidResponse(_)
	)
}

impl RouterFailure for AddPortError {
	fn router_unreachable(&self) -> bool {
		matches!(self, Self::RequestError(error) if transport_failure(error))
	}
}

impl RouterFailure for RemovePortError {
	fn router_unreachable(&self) -> bool {
		matches!(self, Self::RequestError(error) if transport_failure(error))
	}
}

impl RouterFailure for GetExternalIpError {
	fn router_unreachable(&self) -> bool {
		matches!(self, Self::RequestError(error) if transport_failure(error))
	}
}

/// A router found on the network, with what has been learnt about it since.
pub(crate) struct Found {
	pub gateway: Gateway<Tokio>,
	permanent_only: AtomicBool,
	external: Mutex<Option<(Instant, IpAddr)>>,
}

impl Found {
	fn new(gateway: Gateway<Tokio>) -> Self {
		Self { gateway, permanent_only: AtomicBool::new(false), external: Mutex::new(None) }
	}

	pub fn permanent_only(&self) -> bool {
		self.permanent_only.load(Ordering::Relaxed)
	}

	pub fn require_permanent_leases(&self) {
		self.permanent_only.store(true, Ordering::Relaxed);
	}

	pub async fn external_ip(&self) -> std::result::Result<IpAddr, GetExternalIpError> {
		if let Some((at, ip)) = *self.external.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
			&& at.elapsed() < EXTERNAL_IP_TTL
		{
			return Ok(ip);
		}
		let ip = self.gateway.get_external_ip().await?;
		*self.external.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), ip));
		Ok(ip)
	}
}

#[derive(Default)]
struct State {
	found: Option<Arc<Found>>,
	search_failed: Option<(Instant, String)>,
}

/// The router the panel talks to. It is searched for on first use and again whenever it stops answering, so a
/// network change heals without a restart.
#[derive(Default)]
pub(crate) struct Router {
	state: AsyncMutex<State>,
}

impl Router {
	pub async fn current(&self) -> Result<Arc<Found>> {
		let mut state = self.state.lock().await;
		if let Some(found) = &state.found {
			return Ok(Arc::clone(found));
		}
		if let Some((at, error)) = &state.search_failed
			&& at.elapsed() < SEARCH_COOLDOWN
		{
			return Err(other(error));
		}
		match search_gateway(SearchOptions::default()).await {
			Ok(gateway) => {
				tracing::info!(router = %gateway.addr, "found a UPnP router");
				let found = Arc::new(Found::new(gateway));
				state.found = Some(Arc::clone(&found));
				state.search_failed = None;
				Ok(found)
			}
			Err(error) => {
				state.search_failed = Some((Instant::now(), error.to_string()));
				Err(other(error))
			}
		}
	}

	pub async fn known(&self) -> Option<Arc<Found>> {
		self.state.lock().await.found.clone()
	}

	async fn forget(&self, stale: &Arc<Found>) {
		let mut state = self.state.lock().await;
		if state.found.as_ref().is_some_and(|found| Arc::ptr_eq(found, stale)) {
			state.found = None;
		}
	}

	/// Runs a request against the router. When the router stops answering it is searched for again and the
	/// request runs once more, because the host may have moved to another network.
	pub async fn run<T, E, Fut>(&self, request: impl Fn(Arc<Found>) -> Fut) -> Result<T>
	where
		E: RouterFailure,
		Fut: Future<Output = std::result::Result<T, E>>,
	{
		let found = self.current().await?;
		match request(Arc::clone(&found)).await {
			Err(error) if error.router_unreachable() => {
				tracing::info!(%error, "the UPnP router stopped answering, searching for it again");
				self.forget(&found).await;
				let found = self.current().await?;
				request(found).await.map_err(other)
			}
			result => result.map_err(other),
		}
	}
}
