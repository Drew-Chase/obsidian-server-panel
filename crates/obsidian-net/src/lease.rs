use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use igd_next::{AddPortError, RequestError};
use tokio::task::JoinHandle;

use crate::Protocol;
use crate::router::{Found, Router};

pub(crate) const LEASE_SECS: u32 = 7200;
pub(crate) const RENEW_EVERY: Duration = Duration::from_secs(3600);
const RETRY_BASE: Duration = Duration::from_secs(30);
const SHORT_DESCRIPTION: &str = "Obsidian";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeaseKind {
	Timed,
	Permanent,
}

#[derive(Debug, Default, Clone)]
pub(crate) struct LeaseState {
	pub active: bool,
	pub placed: bool,
	pub permanent: bool,
	pub error: Option<String>,
}

pub(crate) struct Lease {
	pub task: JoinHandle<()>,
	pub state: Arc<Mutex<LeaseState>>,
}

#[derive(Clone)]
pub(crate) struct Target {
	pub port: u16,
	pub protocol: Protocol,
	pub description: String,
}

pub(crate) fn retry_delay(failures: u32) -> Duration {
	RETRY_BASE.saturating_mul(1 << failures.min(10)).min(RENEW_EVERY)
}

fn needs_permanent_lease(error: &AddPortError) -> bool {
	matches!(
		error,
		AddPortError::OnlyPermanentLeasesSupported | AddPortError::RequestError(RequestError::ErrorCode(402, _))
	)
}

async fn add_mapping(found: &Found, target: &Target, local: SocketAddr, description: &str) -> Result<LeaseKind, AddPortError> {
	if !found.permanent_only() {
		match found.gateway.add_port(target.protocol.into(), target.port, local, LEASE_SECS, description).await {
			Ok(()) => return Ok(LeaseKind::Timed),
			Err(error) if needs_permanent_lease(&error) => {}
			Err(error) => return Err(error),
		}
	}
	found.gateway.add_port(target.protocol.into(), target.port, local, 0, description).await?;
	if !found.permanent_only() {
		tracing::info!(port = target.port, "the router only accepts permanent UPnP leases, using those");
		found.require_permanent_leases();
	}
	Ok(LeaseKind::Permanent)
}

async fn add_with_short_fallback(found: &Found, target: &Target, local: SocketAddr) -> Result<LeaseKind, AddPortError> {
	match add_mapping(found, target, local, &target.description).await {
		Err(AddPortError::DescriptionTooLong) => add_mapping(found, target, local, SHORT_DESCRIPTION).await,
		result => result,
	}
}

fn record(state: &Mutex<LeaseState>, update: impl FnOnce(&mut LeaseState)) -> LeaseState {
	let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
	let before = state.clone();
	update(&mut state);
	before
}

/// Adds the mapping, or renews it. The local address is read every time, so a new address after a network
/// change is picked up by the next renewal.
pub(crate) async fn attempt(router: &Router, target: &Target, state: &Mutex<LeaseState>) -> bool {
	let result = match local_ip_address::local_ip() {
		Ok(ip) => {
			let local = SocketAddr::new(ip, target.port);
			router
				.run(|found| {
					let target = target.clone();
					async move { add_with_short_fallback(&found, &target, local).await }
				})
				.await
		}
		Err(error) => Err(crate::other(error)),
	};
	match result {
		Ok(kind) => {
			let before = record(state, |state| {
				*state = LeaseState { active: true, placed: true, permanent: kind == LeaseKind::Permanent, error: None };
			});
			if before.error.is_some() {
				tracing::info!(port = target.port, protocol = target.protocol.as_str(), "UPnP mapping restored");
			}
			true
		}
		Err(error) => {
			let message = error.to_string();
			let before = record(state, |state| {
				state.active = false;
				state.error = Some(message.clone());
			});
			if before.error.is_none() {
				tracing::warn!(%error, port = target.port, protocol = target.protocol.as_str(), "UPnP port mapping failed, retrying");
			} else {
				tracing::debug!(%error, port = target.port, protocol = target.protocol.as_str(), "UPnP port mapping still failing");
			}
			false
		}
	}
}

pub(crate) async fn maintain(router: Arc<Router>, target: Target, state: Arc<Mutex<LeaseState>>, mut healthy: bool) {
	let mut failures = 0u32;
	loop {
		tokio::time::sleep(if healthy { RENEW_EVERY } else { retry_delay(failures) }).await;
		healthy = attempt(&router, &target, &state).await;
		failures = if healthy { 0 } else { failures + 1 };
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn retries_back_off_up_to_the_renew_interval() {
		let delays: Vec<u64> = (0..9).map(|failures| retry_delay(failures).as_secs()).collect();
		assert_eq!(delays, [30, 60, 120, 240, 480, 960, 1920, 3600, 3600]);
		assert_eq!(retry_delay(u32::MAX), RENEW_EVERY);
	}

	#[test]
	fn only_the_refusals_about_lease_length_switch_to_permanent_leases() {
		assert!(needs_permanent_lease(&AddPortError::OnlyPermanentLeasesSupported));
		assert!(needs_permanent_lease(&AddPortError::RequestError(RequestError::ErrorCode(402, "Invalid Args".into()))));
		assert!(!needs_permanent_lease(&AddPortError::PortInUse));
		assert!(!needs_permanent_lease(&AddPortError::ActionNotAuthorized));
		assert!(!needs_permanent_lease(&AddPortError::RequestError(RequestError::ErrorCode(500, "Internal".into()))));
	}
}
