use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::io::AsyncWriteExt;
use tokio::process::ChildStdin;
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc};

use crate::config::ConsoleProfile;
use crate::protocol::{RunState, RunnerInfo, RunnerMsg};

pub const BACKLOG_LINES: usize = 1000;
const EVENT_CAPACITY: usize = 1024;

#[derive(Debug, Clone, Copy)]
pub enum Control {
	Kill,
}

#[derive(Debug, Clone, Copy)]
pub struct Status {
	pub state: RunState,
	pub pid: Option<u32>,
	pub started_at: Option<DateTime<Utc>>,
}

pub struct Shared {
	lines: Mutex<VecDeque<String>>,
	status: Mutex<Status>,
	events: broadcast::Sender<RunnerMsg>,
	stdin: AsyncMutex<Option<ChildStdin>>,
	control: mpsc::Sender<Control>,
	stop_requested: AtomicBool,
	info: RunnerInfo,
	profile: ConsoleProfile,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
	mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
	pub fn new(control: mpsc::Sender<Control>, info: RunnerInfo, profile: ConsoleProfile) -> Self {
		let (events, _) = broadcast::channel(EVENT_CAPACITY);
		Self {
			lines: Mutex::new(VecDeque::with_capacity(BACKLOG_LINES)),
			status: Mutex::new(Status { state: RunState::Starting, pid: None, started_at: None }),
			events,
			stdin: AsyncMutex::new(None),
			control,
			stop_requested: AtomicBool::new(false),
			info,
			profile,
		}
	}

	pub fn push_line(&self, text: String) {
		let mut lines = lock(&self.lines);
		if lines.len() == BACKLOG_LINES {
			lines.pop_front();
		}
		lines.push_back(text.clone());
		if self.profile.ready_markers.iter().any(|marker| text.contains(marker.as_str())) {
			self.mark_ready();
		}
		let _ = self.events.send(RunnerMsg::Line { text });
	}

	pub fn describe(&self, status: Status) -> RunnerMsg {
		RunnerMsg::Status {
			state: status.state,
			pid: status.pid,
			started_at: status.started_at,
			runner: Some(self.info.clone()),
		}
	}

	pub fn mark_ready(&self) {
		let mut status = lock(&self.status);
		if status.state == RunState::Starting {
			status.state = RunState::Running;
			let _ = self.events.send(self.describe(*status));
		}
	}

	pub fn status(&self) -> Status {
		*lock(&self.status)
	}

	pub fn set_status(&self, status: Status) {
		let mut current = lock(&self.status);
		*current = status;
		let _ = self.events.send(self.describe(status));
	}

	pub fn subscribe(&self, backlog: bool) -> (Status, Vec<String>, broadcast::Receiver<RunnerMsg>) {
		let lines = lock(&self.lines);
		let status = *lock(&self.status);
		let receiver = self.events.subscribe();
		let backlog = if backlog { lines.iter().cloned().collect() } else { Vec::new() };
		(status, backlog, receiver)
	}

	pub async fn attach_stdin(&self, stdin: Option<ChildStdin>) {
		*self.stdin.lock().await = stdin;
	}

	pub async fn send_line(&self, line: &str) {
		let mut guard = self.stdin.lock().await;
		let Some(stdin) = guard.as_mut() else { return };
		if let Err(error) = stdin.write_all(format!("{line}\n").as_bytes()).await {
			tracing::warn!(%error, "failed to write to server stdin");
		}
	}

	pub async fn stop(&self, timeout: Duration) {
		if !matches!(self.status().state, RunState::Starting | RunState::Running) {
			return;
		}
		self.stop_requested.store(true, Ordering::Release);
		self.set_state(RunState::Stopping);
		self.send_line(&self.profile.stop_command).await;
		let control = self.control.clone();
		tokio::spawn(async move {
			tokio::time::sleep(timeout).await;
			let _ = control.send(Control::Kill).await;
		});
	}

	pub async fn kill(&self) {
		self.stop_requested.store(true, Ordering::Release);
		let _ = self.control.send(Control::Kill).await;
	}

	pub async fn detach_stdin(&self) {
		self.attach_stdin(None).await;
	}

	pub fn finish(&self, code: Option<i32>) {
		let requested = self.stop_requested.load(Ordering::Acquire);
		let state = if requested || code == Some(0) { RunState::Stopped } else { RunState::Crashed };
		self.set_status(Status { state, pid: None, started_at: None });
		let _ = self.events.send(RunnerMsg::Exited { code });
	}

	fn set_state(&self, state: RunState) {
		let mut status = lock(&self.status);
		status.state = state;
		let _ = self.events.send(self.describe(*status));
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::protocol::ClientMsg;

	fn shared() -> Shared {
		shared_with(ConsoleProfile::default())
	}

	fn shared_with(profile: ConsoleProfile) -> Shared {
		Shared::new(mpsc::channel(1).0, RunnerInfo { protocol: crate::protocol::PROTOCOL_VERSION, build: "test".into(), sandboxed: false }, profile)
	}

	#[test]
	fn done_line_marks_the_server_ready() {
		let shared = shared();
		shared.push_line("[12:00:00] [Server thread/INFO]: Starting minecraft server version 1.21.4".into());
		assert_eq!(shared.status().state, RunState::Starting);
		shared.push_line("[12:00:05] [Server thread/INFO]: Done (4.2s)! For help, type \"help\"".into());
		assert_eq!(shared.status().state, RunState::Running);
	}

	#[test]
	fn a_proxy_is_ready_on_its_own_marker() {
		let shared = shared_with(ConsoleProfile { ready_markers: vec!["Listening on /".into()], stop_command: "end".into() });
		shared.push_line("[12:00:05 INFO]: Done (4.2s)!".into());
		assert_eq!(shared.status().state, RunState::Starting);
		shared.push_line("[12:00:06 INFO]: Listening on /0.0.0.0:25577".into());
		assert_eq!(shared.status().state, RunState::Running);
	}

	#[test]
	fn ready_only_promotes_a_starting_server() {
		let shared = shared();
		shared.mark_ready();
		assert_eq!(shared.status().state, RunState::Running);
		shared.set_state(RunState::Stopping);
		shared.mark_ready();
		assert_eq!(shared.status().state, RunState::Stopping);
	}

	#[test]
	fn ready_is_a_protocol_message() {
		let encoded = crate::protocol::encode(&ClientMsg::Ready).unwrap();
		assert_eq!(encoded, b"{\"type\":\"ready\"}\n");
	}
}
