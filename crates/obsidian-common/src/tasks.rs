use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::cancel::Control;
use crate::{CommonError, EventBus, InstanceId, Result, UserId};

const TOPIC: &str = "tasks";
const MAX_RETAINED: usize = 256;
const CANCELLING: &str = "Cancelling";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
	Running,
	Finished,
	Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaskRecord {
	pub id: u64,
	pub kind: String,
	pub title: String,
	pub owner: Option<UserId>,
	pub status: TaskStatus,
	pub progress: f32,
	pub message: String,
	pub result: Option<Value>,
	pub error: Option<String>,
	/// Whether a cancel request would be accepted right now.
	pub cancellable: bool,
	pub created_at: DateTime<Utc>,
	pub updated_at: DateTime<Utc>,
}

#[derive(Debug)]
struct Shared {
	next_id: AtomicU64,
	tasks: Mutex<BTreeMap<u64, TaskRecord>>,
	controls: Mutex<HashMap<u64, Arc<Control>>>,
	bus: EventBus,
}

impl Shared {
	fn lock(&self) -> MutexGuard<'_, BTreeMap<u64, TaskRecord>> {
		self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn controls(&self) -> MutexGuard<'_, HashMap<u64, Arc<Control>>> {
		self.controls.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn publish(&self, owner: Option<UserId>, data: Value) {
		match owner {
			Some(owner) => self.bus.publish_to(owner, TOPIC, data),
			None => self.bus.publish(TOPIC, data),
		}
	}

	fn emit(&self, record: &TaskRecord) {
		self.publish(record.owner, serde_json::to_value(record).unwrap_or_default());
	}
}

#[derive(Debug, Clone)]
pub struct TaskRegistry {
	shared: Arc<Shared>,
}

impl TaskRegistry {
	pub fn new(bus: EventBus) -> Self {
		Self {
			shared: Arc::new(Shared {
				next_id: AtomicU64::new(1),
				tasks: Mutex::new(BTreeMap::new()),
				controls: Mutex::default(),
				bus,
			}),
		}
	}

	pub fn create(
		&self,
		kind: impl Into<String>,
		title: impl Into<String>,
		owner: Option<UserId>,
	) -> TaskHandle {
		let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
		let now = Utc::now();
		let record = TaskRecord {
			id,
			kind: kind.into(),
			title: title.into(),
			owner,
			status: TaskStatus::Running,
			progress: 0.0,
			message: String::new(),
			result: None,
			error: None,
			cancellable: false,
			created_at: now,
			updated_at: now,
		};
		{
			let mut tasks = self.shared.lock();
			if tasks.len() >= MAX_RETAINED {
				let excess = tasks.len() + 1 - MAX_RETAINED;
				let stale: Vec<u64> = tasks
					.iter()
					.filter(|(_, task)| task.status != TaskStatus::Running)
					.map(|(id, _)| *id)
					.take(excess)
					.collect();
				for id in stale {
					tasks.remove(&id);
				}
			}
			tasks.insert(id, record.clone());
		}
		self.shared.emit(&record);
		let control = Arc::new(Control::default());
		self.shared.controls().insert(id, Arc::clone(&control));
		TaskHandle { id, control, shared: Arc::clone(&self.shared) }
	}

	pub fn list(&self) -> Vec<TaskRecord> {
		self.shared.lock().values().cloned().collect()
	}

	pub fn list_for(&self, user: UserId) -> Vec<TaskRecord> {
		self.shared
			.lock()
			.values()
			.filter(|task| task.owner.is_none_or(|owner| owner == user))
			.cloned()
			.collect()
	}

	pub fn get(&self, id: u64) -> Option<TaskRecord> {
		self.shared.lock().get(&id).cloned()
	}

	/// Asks a running task to stop. It ends as failed once its cleanup is done.
	pub fn cancel(&self, id: u64) -> Result<()> {
		let control = self.shared.controls().get(&id).cloned();
		let snapshot = {
			let mut tasks = self.shared.lock();
			let task = tasks.get_mut(&id).ok_or_else(|| CommonError::NotFound(format!("task {id}")))?;
			let Some(control) = control.filter(|_| task.cancellable && task.status == TaskStatus::Running) else {
				return Err(CommonError::Conflict("this task can't be cancelled right now".into()));
			};
			control.cancel();
			task.cancellable = false;
			task.message = CANCELLING.to_owned();
			task.updated_at = Utc::now();
			task.clone()
		};
		self.shared.emit(&snapshot);
		Ok(())
	}

	pub fn remove(&self, id: u64) -> Option<TaskRecord> {
		let removed = self.shared.lock().remove(&id)?;
		self.shared.publish(removed.owner, json!({ "id": removed.id, "removed": true }));
		Some(removed)
	}
}

#[derive(Debug, Clone)]
pub struct TaskHandle {
	id: u64,
	control: Arc<Control>,
	shared: Arc<Shared>,
}

impl TaskHandle {
	pub fn id(&self) -> u64 {
		self.id
	}

	pub fn progress(&self, fraction: f32, message: impl Into<String>) {
		if self.control.is_cancelled() {
			return;
		}
		let message = message.into();
		let updated = self.change(|task| {
			task.progress = fraction.clamp(0.0, 1.0);
			task.message = message;
		});
		if let Some(task) = updated {
			self.shared.bus.publish_bulk(task.owner, TOPIC, serde_json::to_value(&task).unwrap_or_default());
		}
	}

	/// Runs `work` and drops it when the user cancels the task. Use it only for work that is safe to stop at any await.
	pub async fn cancellable<T>(&self, work: impl Future<Output = Result<T>>) -> Result<T> {
		let before = self.allow_cancel(true);
		let outcome = self.control.run(work).await;
		self.allow_cancel(before);
		outcome
	}

	/// Keeps `cancellable` from stopping until `work` is done, for steps that run on other threads or must not be cut in half.
	pub async fn shield<T>(&self, work: impl Future<Output = T>) -> T {
		self.control.shield(work).await
	}

	/// For work that polls `check_cancelled` itself. Returns what was allowed before.
	pub fn allow_cancel(&self, allowed: bool) -> bool {
		let mut before = false;
		self.update(|task| before = std::mem::replace(&mut task.cancellable, allowed));
		before
	}

	pub fn check_cancelled(&self) -> Result<()> {
		if self.control.is_cancelled() { Err(CommonError::Cancelled) } else { Ok(()) }
	}

	pub fn cancel(&self) {
		self.control.cancel();
	}

	/// Records the server this task is creating, so cancelling can remove it again.
	pub fn set_created(&self, instance: InstanceId) {
		let _ = self.control.created.set(instance);
	}

	pub fn created(&self) -> Option<InstanceId> {
		self.control.created.get().copied()
	}

	pub fn finish(&self, result: Value) {
		self.update(|task| {
			task.status = TaskStatus::Finished;
			task.progress = 1.0;
			task.result = Some(result);
			task.cancellable = false;
		});
		self.shared.controls().remove(&self.id);
	}

	pub fn fail(&self, error: impl Display) {
		let error = error.to_string();
		self.update(|task| {
			task.status = TaskStatus::Failed;
			task.error = Some(error);
			task.cancellable = false;
		});
		self.shared.controls().remove(&self.id);
	}

	/// Fails a task that created a server and left it in place, naming it in the result so the server can be opened
	/// or removed from where the failure is shown.
	pub fn fail_leaving(&self, error: impl Display, instance: InstanceId) {
		self.change(|task| task.result = Some(json!({ "instance_id": instance })));
		self.fail(error);
	}

	fn update(&self, change: impl FnOnce(&mut TaskRecord)) {
		if let Some(task) = self.change(change) {
			self.shared.emit(&task);
		}
	}

	fn change(&self, change: impl FnOnce(&mut TaskRecord)) -> Option<TaskRecord> {
		let mut tasks = self.shared.lock();
		let task = tasks.get_mut(&self.id)?;
		change(task);
		task.updated_at = Utc::now();
		Some(task.clone())
	}
}

#[cfg(test)]
mod tests {
	use std::future::pending;
	use std::time::Duration;

	use super::*;

	#[tokio::test]
	async fn cancelling_waits_for_shielded_work() {
		let tasks = TaskRegistry::new(EventBus::new());
		let task = tasks.create("test", "test", None);
		assert!(tasks.cancel(task.id()).is_err(), "tasks opt in");
		let (shielded, finished) = (task.clone(), Arc::new(Mutex::new(false)));
		let seen = Arc::clone(&finished);
		let job = tokio::spawn(async move {
			let work = async {
				shielded.shield(tokio::time::sleep(Duration::from_millis(50))).await;
				*seen.lock().unwrap() = true;
				pending::<Result<()>>().await
			};
			shielded.cancellable(work).await
		});
		tokio::time::sleep(Duration::from_millis(10)).await;
		tasks.cancel(task.id()).unwrap();
		assert!(tasks.cancel(task.id()).is_err(), "a second request changes nothing");
		assert!(matches!(job.await.unwrap(), Err(CommonError::Cancelled)));
		assert!(*finished.lock().unwrap());
		task.fail(CommonError::Cancelled);
		assert_eq!(tasks.get(task.id()).unwrap().error.as_deref(), Some("cancelled"));
	}
}
