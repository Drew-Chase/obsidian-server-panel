//! Power actions that outlive the request that asked for them, and restarts after a crash.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use obsidian_common::{CommonError, InstanceId, Result};
use obsidian_runner::RunState;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use utoipa::ToSchema;

use crate::hooks::CrashOutcome;
use crate::manager::InstanceManager;

/// Quick failures still reach the caller. Anything slower carries on in the background.
const RESPONSE_WAIT: Duration = Duration::from_secs(5);
const CRASH_LIMIT: usize = 3;
const CRASH_WINDOW: Duration = Duration::from_secs(10 * 60);
const CRASH_RESTART_DELAY: Duration = Duration::from_secs(10);
const RUNNER_EXIT_LIMIT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
	Start,
	Stop,
	Restart,
	Kill,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Restarts(Arc<Mutex<HashMap<InstanceId, Arc<()>>>>);

/// A restart that is under way. Stopping the server cancels it.
pub(crate) struct Restart {
	id: InstanceId,
	token: Arc<()>,
	restarts: Restarts,
}

impl Restarts {
	pub fn begin(&self, id: InstanceId) -> Result<Restart> {
		let mut restarts = self.lock();
		if restarts.contains_key(&id) {
			return Err(CommonError::Conflict("the server is already restarting".into()));
		}
		let token = Arc::new(());
		restarts.insert(id, Arc::clone(&token));
		Ok(Restart { id, token, restarts: self.clone() })
	}

	pub fn cancel(&self, id: InstanceId) {
		self.lock().remove(&id);
	}

	pub fn pending(&self, id: InstanceId) -> bool {
		self.lock().contains_key(&id)
	}

	fn lock(&self) -> MutexGuard<'_, HashMap<InstanceId, Arc<()>>> {
		self.0.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

impl Restart {
	pub fn is_cancelled(&self) -> bool {
		!self.restarts.lock().get(&self.id).is_some_and(|token| Arc::ptr_eq(token, &self.token))
	}
}

impl Drop for Restart {
	fn drop(&mut self) {
		if !self.is_cancelled() {
			self.restarts.cancel(self.id);
		}
	}
}

/// Remembers recent crashes, so a server that keeps crashing is left stopped.
#[derive(Debug, Default)]
pub struct CrashHistory(Vec<Instant>);

impl CrashHistory {
	/// Returns the number of this crash within the window, or `None` once the limit is passed.
	fn record(&mut self, now: Instant) -> Option<usize> {
		self.0.retain(|at| now.duration_since(*at) < CRASH_WINDOW);
		self.0.push(now);
		if self.0.len() > CRASH_LIMIT {
			self.0.clear();
			return None;
		}
		Some(self.0.len())
	}
}

impl InstanceManager {
	/// Runs the action to the end even if the caller goes away. Returns its error if it fails within a few seconds, and
	/// writes later failures to the console.
	pub async fn power(&self, id: InstanceId, action: PowerAction) -> Result<()> {
		let manager = self.clone();
		let mut job = tokio::spawn(async move {
			let outcome = match action {
				PowerAction::Start => manager.start(id).await,
				PowerAction::Stop => manager.stop(id).await,
				PowerAction::Restart => manager.restart(id).await,
				PowerAction::Kill => manager.kill(id).await,
			};
			if let Err(error) = &outcome {
				tracing::warn!(%error, instance = id, ?action, "power action failed");
				if !matches!(error, CommonError::Conflict(_)) {
					manager.panel_line(id, &format!("The server could not {}: {error}", action.verb()));
				}
			}
			outcome
		});
		match tokio::time::timeout(RESPONSE_WAIT, &mut job).await {
			Ok(outcome) => outcome.map_err(|error| CommonError::Other(format!("the power action ended early: {error}")))?,
			Err(_) => Ok(()),
		}
	}

	pub(crate) async fn recover_from_crash(&self, id: InstanceId) {
		let Ok(instance) = self.get(id).await else { return };
		if !instance.crash_restart || !self.is_crashed(id) {
			return;
		}
		let recorded = self.live().entry(id).or_default().crashes.record(Instant::now());
		let Some(attempt) = recorded else {
			self.panel_line(id, "The server keeps crashing, so it was left stopped.");
			self.report_crash(&instance, CrashOutcome::GaveUp { crashes: CRASH_LIMIT + 1 }).await;
			return;
		};
		self.panel_line(
			id,
			&format!("The server crashed. Restarting in {} seconds (attempt {attempt} of {CRASH_LIMIT}).", CRASH_RESTART_DELAY.as_secs()),
		);
		self.report_crash(&instance, CrashOutcome::Restarting { attempt, limit: CRASH_LIMIT }).await;
		tokio::time::sleep(CRASH_RESTART_DELAY).await;
		let still_wanted = self.get(id).await.is_ok_and(|instance| instance.crash_restart);
		if !still_wanted || !self.is_crashed(id) {
			return;
		}
		let _ = self.wait_runner_exit(id, RUNNER_EXIT_LIMIT).await;
		if let Err(error) = self.start(id).await {
			tracing::error!(%error, instance = id, "restart after a crash failed");
			self.panel_line(id, &format!("The server could not restart: {error}"));
		}
	}

	async fn report_crash(&self, instance: &crate::Instance, outcome: CrashOutcome) {
		if let Some(hook) = self.on_crash.get() {
			hook.crashed(instance, outcome).await;
		}
	}

	fn is_crashed(&self, id: InstanceId) -> bool {
		self.current_status(id).state == RunState::Crashed
	}
}

impl PowerAction {
	fn verb(self) -> &'static str {
		match self {
			Self::Start => "start",
			Self::Stop => "stop",
			Self::Restart => "restart",
			Self::Kill => "be killed",
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_crash_loop_is_stopped_after_the_limit() {
		let mut history = CrashHistory::default();
		let start = Instant::now();
		let at = |seconds| start + Duration::from_secs(seconds);
		assert_eq!(history.record(at(0)), Some(1));
		assert_eq!(history.record(at(60)), Some(2));
		assert_eq!(history.record(at(120)), Some(3));
		assert_eq!(history.record(at(180)), None);
		assert_eq!(history.record(at(240)), Some(1), "a start by hand gets fresh attempts");
	}

	#[test]
	fn crashes_far_apart_never_reach_the_limit() {
		let mut history = CrashHistory::default();
		let start = Instant::now();
		for hour in 0..10 {
			assert_eq!(history.record(start + Duration::from_secs(hour * 3600)), Some(1));
		}
	}

	#[test]
	fn stopping_cancels_a_restart() {
		let restarts = Restarts::default();
		let first = restarts.begin(1).unwrap();
		assert!(restarts.begin(1).is_err());
		restarts.cancel(1);
		assert!(first.is_cancelled());
		let second = restarts.begin(1).unwrap();
		drop(first);
		assert!(!second.is_cancelled(), "a cancelled restart leaves the next one alone");
	}
}
