use std::sync::Arc;

use tokio::sync::OnceCell;
use tracing::{info, warn};

use crate::config::Config;
use crate::state::AppState;

/// The `stop_grace_period` the README and the image's compose examples give the container.
pub const DOCKER_GRACE_SECS: u64 = 90;
/// Time left after the servers stop for the final database save and the process exit.
const EXIT_MARGIN_SECS: u64 = 5;

/// How long the host lets the panel run after the stop signal, if that is known.
/// Only Docker has such a limit by default; `OBSIDIAN_STOP_GRACE_SECS` sets it elsewhere, and `0` turns the check off.
pub fn grace_secs(config: &Config) -> Option<u64> {
	config
		.stop_grace_secs
		.or(cfg!(feature = "docker").then_some(DOCKER_GRACE_SECS))
		.filter(|secs| *secs > 0)
}

/// The longest stop timeout that still fits inside the grace period.
pub fn max_stop_timeout_secs(config: &Config) -> Option<u64> {
	grace_secs(config).map(|grace| grace.saturating_sub(EXIT_MARGIN_SECS))
}

pub fn exceeds_grace(config: &Config, stop_timeout_secs: u64) -> bool {
	max_stop_timeout_secs(config).is_some_and(|max| stop_timeout_secs > max)
}

pub fn warn_if_exceeds_grace(config: &Config, stop_timeout_secs: u64) {
	if let (true, Some(grace)) = (exceeds_grace(config, stop_timeout_secs), grace_secs(config)) {
		warn!(
			stop_timeout_secs,
			grace_secs = grace,
			"the stop timeout is longer than the grace period the host allows, so a server may be killed while it saves; \
			 raise stop_grace_period (or --stop-timeout) above the stop timeout"
		);
	}
}

/// Runs the shutdown work once, however many callers ask for it.
/// The database is saved before anything slow, so a kill during the stops loses nothing.
#[derive(Clone, Default)]
pub struct Shutdown {
	done: Arc<OnceCell<()>>,
}

impl Shutdown {
	pub async fn run(&self, state: &AppState) {
		self.done
			.get_or_init(|| async {
				if let Err(error) = state.db.flush().await {
					warn!(%error, "could not save the database at the start of shutdown");
				}
				if cfg!(feature = "docker") {
					info!("stopping running servers before the container exits");
					state.instances.stop_all().await;
				}
			})
			.await;
	}

	/// Starts shutting down the moment the process is told to stop, without waiting for the web server to drain.
	pub fn on_signal(&self, state: AppState) {
		let shutdown = self.clone();
		actix_web::rt::spawn(async move {
			wait_for_signal().await;
			shutdown.run(&state).await;
		});
	}
}

#[cfg(unix)]
async fn wait_for_signal() {
	use tokio::signal::unix::{SignalKind, signal};
	let (Ok(mut term), Ok(mut int)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt())) else {
		return std::future::pending().await;
	};
	tokio::select! {
		_ = term.recv() => {}
		_ = int.recv() => {}
	}
}

#[cfg(not(unix))]
async fn wait_for_signal() {
	if tokio::signal::ctrl_c().await.is_err() {
		std::future::pending::<()>().await;
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn config(grace: Option<u64>) -> Config {
		Config { stop_grace_secs: grace, ..Config::default() }
	}

	#[test]
	fn timeout_must_fit_inside_the_grace_period() {
		let config = config(Some(90));
		assert_eq!(max_stop_timeout_secs(&config), Some(85));
		assert!(!exceeds_grace(&config, 85));
		assert!(exceeds_grace(&config, 86));
		assert!(exceeds_grace(&config, 600));
	}

	#[test]
	fn zero_turns_the_check_off() {
		let config = config(Some(0));
		assert_eq!(grace_secs(&config), None);
		assert!(!exceeds_grace(&config, 600));
	}

	#[test]
	fn default_grace_follows_the_docker_feature() {
		let expected = cfg!(feature = "docker").then_some(DOCKER_GRACE_SECS);
		assert_eq!(grace_secs(&config(None)), expected);
	}
}
