use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use chrono_tz::Tz;
use obsidian_common::{CommonError, Event, EventBus, EventTracker, InstanceEvent, InstanceId, Result};
use obsidian_db::Db;
use sqlx::SqlitePool;
use tokio::sync::{Notify, broadcast};
use tokio::task::JoinHandle;

use crate::calendar::{describe_following, describe_step, next_after};
use crate::chain;
use crate::model::{MissedPolicy, Schedule, Step, Trigger};
use crate::{ActionExecutor, FailureNotifier};
use crate::store::{self, RunStatus, ScheduleRecord};

const MAX_IDLE: Duration = Duration::from_secs(60);
const MIN_IDLE: Duration = Duration::from_secs(1);
const MISSED_AFTER: TimeDelta = TimeDelta::seconds(120);

type Timers = HashMap<i64, (InstanceId, JoinHandle<()>)>;

pub struct Scheduler {
	db: Db,
	bus: EventBus,
	executor: Arc<dyn ActionExecutor>,
	notifier: Arc<dyn FailureNotifier>,
	tz: RwLock<Tz>,
	wake: Notify,
	running: Mutex<HashSet<i64>>,
}

struct RunGuard<'a> {
	scheduler: &'a Scheduler,
	id: i64,
}

impl Drop for RunGuard<'_> {
	fn drop(&mut self) {
		self.scheduler.running().remove(&self.id);
	}
}

impl Scheduler {
	pub fn new(
		db: Db,
		bus: EventBus,
		executor: Arc<dyn ActionExecutor>,
		notifier: Arc<dyn FailureNotifier>,
		tz: Tz,
	) -> Self {
		Self { db, bus, executor, notifier, tz: RwLock::new(tz), wake: Notify::new(), running: Mutex::default() }
	}

	pub fn tz(&self) -> Tz {
		*self.tz.read().unwrap_or_else(PoisonError::into_inner)
	}

	pub async fn set_tz(&self, tz: Tz) -> Result<()> {
		*self.tz.write().unwrap_or_else(PoisonError::into_inner) = tz;
		self.refresh(false).await?;
		self.wake();
		Ok(())
	}

	pub fn spawn(self: &Arc<Self>) -> JoinHandle<()> {
		let scheduler = Arc::clone(self);
		tokio::spawn(async move { scheduler.run().await })
	}

	pub fn wake(&self) {
		self.wake.notify_one();
	}

	pub async fn list(&self, instance: InstanceId) -> Result<Vec<ScheduleRecord>> {
		let mut records = store::list(self.pool(), instance).await?;
		let names: HashMap<i64, String> =
			records.iter().map(|record| (record.id, record.schedule.name.clone())).collect();
		for record in &mut records {
			if let Trigger::AfterSchedule { schedule_id, .. } = record.schedule.trigger
				&& let Some(name) = names.get(&schedule_id)
			{
				record.description = describe_following(&record.schedule, Some(name));
			}
		}
		Ok(records)
	}

	pub async fn get(&self, id: i64) -> Result<ScheduleRecord> {
		let mut record = store::get(self.pool(), id).await?;
		self.label(&mut record).await;
		Ok(record)
	}

	pub async fn duplicate(&self, id: i64) -> Result<ScheduleRecord> {
		let source = store::get(self.pool(), id).await?;
		let siblings = store::list(self.pool(), source.instance_id).await?;
		let mut schedule = source.schedule;
		schedule.name = chain::copy_name(&schedule.name, siblings.iter().map(|sibling| sibling.schedule.name.as_str()));
		schedule.enabled = false;
		self.create(source.instance_id, schedule).await
	}

	pub async fn create(&self, instance: InstanceId, schedule: Schedule) -> Result<ScheduleRecord> {
		schedule.validate()?;
		chain::validate(self.pool(), instance, None, &schedule).await?;
		let next = self.next_timestamp(&schedule, Utc::now());
		ensure_upcoming(&schedule, next)?;
		let id = store::insert(self.pool(), instance, &schedule, next).await?;
		self.wake();
		self.get(id).await
	}

	pub async fn update(&self, id: i64, schedule: Schedule) -> Result<ScheduleRecord> {
		schedule.validate()?;
		let current = store::get(self.pool(), id).await?;
		chain::validate(self.pool(), current.instance_id, Some(id), &schedule).await?;
		let next = self.next_timestamp(&schedule, Utc::now());
		ensure_upcoming(&schedule, next)?;
		let expired = current.expired && !schedule.enabled && current.schedule.trigger == schedule.trigger;
		store::update(self.pool(), id, &schedule, next, expired).await?;
		self.wake();
		self.get(id).await
	}

	pub async fn delete(&self, id: i64) -> Result<()> {
		let record = store::get(self.pool(), id).await?;
		store::delete(self.pool(), id).await?;
		for follower in store::enabled_for_instance(self.pool(), record.instance_id).await? {
			if chain::follows(&follower, id) {
				store::set_next(self.pool(), follower.id, None, false).await?;
			}
		}
		self.wake();
		Ok(())
	}

	pub async fn runs(&self, id: i64, limit: u32) -> Result<Vec<store::ScheduleRun>> {
		store::get(self.pool(), id).await?;
		store::runs(self.pool(), id, limit).await
	}

	pub async fn run_now(self: &Arc<Self>, id: i64) -> Result<()> {
		let record = store::get(self.pool(), id).await?;
		if self.running().contains(&id) {
			return Err(CommonError::Conflict("this schedule is already running".into()));
		}
		self.spawn_run(record, None);
		Ok(())
	}

	fn pool(&self) -> &SqlitePool {
		self.db.pool()
	}

	#[cfg(test)]
	pub(crate) fn db_pool(&self) -> &SqlitePool {
		self.pool()
	}

	#[cfg(test)]
	pub(crate) fn is_busy(&self, id: i64) -> bool {
		self.running().contains(&id)
	}

	fn running(&self) -> std::sync::MutexGuard<'_, HashSet<i64>> {
		self.running.lock().unwrap_or_else(PoisonError::into_inner)
	}

	fn next_timestamp(&self, schedule: &Schedule, after: DateTime<Utc>) -> Option<i64> {
		if !schedule.enabled {
			return None;
		}
		next_after(&schedule.trigger, self.tz(), after).map(|run| run.timestamp())
	}

	async fn run(self: Arc<Self>) {
		let events = self.bus.subscribe();
		if let Err(error) = store::finish_interrupted_runs(self.pool(), Utc::now()).await {
			tracing::error!(%error, "failed to close interrupted schedule runs");
		}
		if let Err(error) = self.refresh(true).await {
			tracing::error!(%error, "failed to prepare schedules");
		}
		let listener = Arc::clone(&self);
		tokio::spawn(async move { listener.listen(events).await });
		loop {
			self.fire_due().await;
			let idle = self.idle_duration().await;
			tokio::select! {
				() = tokio::time::sleep(idle) => {}
				() = self.wake.notified() => {}
			}
		}
	}

	pub(crate) async fn refresh(&self, keep_overdue: bool) -> Result<()> {
		let now = Utc::now();
		for record in store::enabled(self.pool()).await? {
			let interval = matches!(record.schedule.trigger, Trigger::Interval { .. });
			if keep_overdue && record.next_run_at.is_some_and(|at| interval || at <= now) {
				continue;
			}
			let next = self.next_timestamp(&record.schedule, now);
			if next.is_none() && matches!(record.schedule.trigger, Trigger::Once { .. }) {
				self.expire(&record, "Never ran: its date had already passed").await;
				continue;
			}
			store::set_next(self.pool(), record.id, next, true).await?;
		}
		Ok(())
	}

	async fn expire(&self, record: &ScheduleRecord, message: &str) {
		let marked = store::expire(self.pool(), record.id).await;
		let recorded = store::record_missed(self.pool(), record.id, message, Utc::now()).await;
		if let Err(error) = marked.and(recorded) {
			tracing::error!(%error, schedule = record.id, "failed to expire schedule");
		}
	}

	pub(crate) async fn fire_due(self: &Arc<Self>) {
		let now = Utc::now();
		let due = match store::due(self.pool(), now.timestamp()).await {
			Ok(due) => due,
			Err(error) => {
				tracing::error!(%error, "failed to load due schedules");
				return;
			}
		};
		for record in due {
			let due_at = record.next_run_at.unwrap_or(now);
			let late = now - due_at > MISSED_AFTER;
			let once = matches!(record.schedule.trigger, Trigger::Once { .. });
			let skipped = late && record.schedule.missed == MissedPolicy::Skip;
			if skipped && once {
				self.expire(&record, &self.late_message(due_at, "skipped, so it expired")).await;
				continue;
			}
			let next = self.next_timestamp(&record.schedule, now);
			if let Err(error) = store::set_next(self.pool(), record.id, next, !once).await {
				tracing::error!(%error, schedule = record.id, "failed to advance schedule");
				continue;
			}
			if skipped {
				let message = self.late_message(due_at, "skipped");
				if let Err(error) = store::record_missed(self.pool(), record.id, &message, now).await {
					tracing::error!(%error, schedule = record.id, "failed to record missed run");
				}
				continue;
			}
			let note = late.then(|| self.late_message(due_at, "ran late"));
			self.spawn_run(record, note);
		}
	}

	fn late_message(&self, due_at: DateTime<Utc>, outcome: &str) -> String {
		let due = due_at.with_timezone(&self.tz()).format("%b %-d, %Y at %-I:%M %p");
		format!("Due {due} while the panel was not running, {outcome}")
	}

	async fn idle_duration(&self) -> Duration {
		let now = Utc::now().timestamp();
		match store::next_due(self.pool()).await {
			Ok(Some(at)) => Duration::from_secs(u64::try_from(at - now).unwrap_or(0)).clamp(MIN_IDLE, MAX_IDLE),
			_ => MAX_IDLE,
		}
	}

	async fn listen(self: Arc<Self>, mut events: broadcast::Receiver<Event>) {
		let mut tracker = EventTracker::default();
		let mut timers = Timers::new();
		loop {
			match events.recv().await {
				Ok(event) => {
					if let Some((instance, kind)) = tracker.observe(&event) {
						self.on_event(instance, kind, &mut timers).await;
					}
				}
				Err(broadcast::error::RecvError::Lagged(skipped)) => {
					tracing::warn!(skipped, "schedule event listener lagged");
				}
				Err(broadcast::error::RecvError::Closed) => break,
			}
		}
	}

	async fn on_event(self: &Arc<Self>, instance: InstanceId, kind: InstanceEvent, timers: &mut Timers) {
		if kind != InstanceEvent::Empty {
			cancel_timers(timers, instance);
		}
		let records = match store::enabled_for_instance(self.pool(), instance).await {
			Ok(records) => records,
			Err(error) => {
				tracing::error!(%error, instance, "failed to load schedules for event");
				return;
			}
		};
		for record in records {
			match (&record.schedule.trigger, kind) {
				(Trigger::OnStart, InstanceEvent::Started)
				| (Trigger::OnStop, InstanceEvent::Stopped)
				| (Trigger::OnCrash, InstanceEvent::Crashed)
				| (Trigger::PlayerJoined, InstanceEvent::PlayerJoined) => self.spawn_run(record, None),
				(Trigger::EmptyFor { minutes }, InstanceEvent::Empty) => {
					let delay = Duration::from_secs(u64::from(*minutes) * 60);
					self.arm_timer(timers, record.id, instance, delay);
				}
				_ => {}
			}
		}
	}

	fn arm_timer(self: &Arc<Self>, timers: &mut Timers, id: i64, instance: InstanceId, delay: Duration) {
		if timers.get(&id).is_some_and(|(_, timer)| !timer.is_finished()) {
			return;
		}
		let scheduler = Arc::clone(self);
		let timer = tokio::spawn(async move {
			tokio::time::sleep(delay).await;
			match store::get(scheduler.pool(), id).await {
				Ok(record) if record.schedule.enabled => scheduler.spawn_run(record, None),
				Ok(_) => {}
				Err(error) => tracing::debug!(%error, schedule = id, "empty-server schedule is gone"),
			}
		});
		timers.insert(id, (instance, timer));
	}

	fn spawn_run(self: &Arc<Self>, record: ScheduleRecord, note: Option<String>) {
		if !self.running().insert(record.id) {
			tracing::info!(schedule = record.id, "skipping run, the previous run is still in progress");
			return;
		}
		let scheduler = Arc::clone(self);
		tokio::spawn(async move {
			let _guard = RunGuard { scheduler: &scheduler, id: record.id };
			let status = scheduler.execute(&record, note).await;
			scheduler.start_followers(&record, status).await;
		});
	}

	async fn execute(&self, record: &ScheduleRecord, note: Option<String>) -> Option<RunStatus> {
		match self.executor.is_suspended(record.instance_id).await {
			Ok(false) => {}
			Ok(true) => {
				let message = "Skipped, because the server is suspended";
				if let Err(error) = store::record_missed(self.pool(), record.id, message, Utc::now()).await {
					tracing::error!(%error, schedule = record.id, "failed to record a skipped run");
				}
				return None;
			}
			Err(error) => tracing::warn!(%error, schedule = record.id, "could not check whether the server is suspended"),
		}
		let run = match store::start_run(self.pool(), record.id, Utc::now()).await {
			Ok(run) => run,
			Err(error) => {
				tracing::error!(%error, schedule = record.id, "failed to record schedule run");
				return None;
			}
		};
		let (status, mut message) = self.run_steps(record.instance_id, &record.schedule.name, &record.schedule.steps).await;
		if let Some(note) = note {
			message = format!("{note}. {message}");
		}
		if let Err(error) = store::finish_run(self.pool(), run, status, &message, Utc::now()).await {
			tracing::error!(%error, schedule = record.id, "failed to finish schedule run");
		}
		if status == RunStatus::Failed {
			self.notify_failure(record, run, &message).await;
		}
		Some(status)
	}

	async fn start_followers(self: &Arc<Self>, record: &ScheduleRecord, status: Option<RunStatus>) {
		let Some(status) = status else { return };
		let candidates = match store::enabled_for_instance(self.pool(), record.instance_id).await {
			Ok(candidates) => candidates,
			Err(error) => {
				tracing::error!(%error, schedule = record.id, "failed to load chained schedules");
				return;
			}
		};
		for follower in candidates {
			if let Trigger::AfterSchedule { schedule_id, condition } = follower.schedule.trigger
				&& schedule_id == record.id
				&& condition.matches(status)
			{
				self.spawn_run(follower, None);
			}
		}
	}

	async fn notify_failure(&self, record: &ScheduleRecord, run: i64, message: &str) {
		if !record.schedule.notify_on_failure {
			return;
		}
		match store::previous_run_failed(self.pool(), record.id, run).await {
			Ok(false) => {}
			Ok(true) => return,
			Err(error) => tracing::warn!(%error, schedule = record.id, "could not read the previous schedule run"),
		}
		let (owner, instance) = match store::instance_owner(self.pool(), record.instance_id).await {
			Ok(Some(found)) => found,
			Ok(None) => return,
			Err(error) => {
				tracing::warn!(%error, schedule = record.id, "could not find who to notify about a failed schedule");
				return;
			}
		};
		let title = format!("Schedule \"{}\" failed on {instance}", record.schedule.name);
		let body = format!("{message}. You are not notified again until it runs successfully.");
		self.notifier.run_failed(owner, &title, &body).await;
	}

	async fn label(&self, record: &mut ScheduleRecord) {
		if let Some(name) = self.followed_name(&record.schedule.trigger).await {
			record.description = describe_following(&record.schedule, Some(&name));
		}
	}

	async fn followed_name(&self, trigger: &Trigger) -> Option<String> {
		let Trigger::AfterSchedule { schedule_id, .. } = trigger else { return None };
		store::get(self.pool(), *schedule_id).await.ok().map(|record| record.schedule.name)
	}

	async fn run_steps(&self, instance: InstanceId, schedule: &str, steps: &[Step]) -> (RunStatus, String) {
		let mut log = Vec::with_capacity(steps.len());
		let mut failed = false;
		for step in steps {
			let label = describe_step(step);
			if step.delay_secs > 0 {
				tokio::time::sleep(Duration::from_secs(step.delay_secs)).await;
			}
			match self.run_step(instance, schedule, step).await {
				Ok(true) => log.push(format!("{label}: ok")),
				Ok(false) => log.push(format!("{label}: skipped, not running")),
				Err(error) => {
					log.push(format!("{label}: failed ({error})"));
					failed = true;
					if !step.continue_on_failure {
						break;
					}
				}
			}
		}
		(if failed { RunStatus::Failed } else { RunStatus::Succeeded }, log.join("; "))
	}

	async fn run_step(&self, instance: InstanceId, schedule: &str, step: &Step) -> Result<bool> {
		if step.only_if_running && !self.executor.is_running(instance).await? {
			return Ok(false);
		}
		self.executor.execute(instance, schedule, step).await?;
		Ok(true)
	}
}

fn cancel_timers(timers: &mut Timers, instance: InstanceId) {
	timers.retain(|_, (owner, timer)| {
		if *owner == instance {
			timer.abort();
			false
		} else {
			true
		}
	});
}

fn ensure_upcoming(schedule: &Schedule, next: Option<i64>) -> Result<()> {
	if schedule.enabled && next.is_none() && matches!(schedule.trigger, Trigger::Once { .. }) {
		return Err(CommonError::Invalid("that date and time has already passed".into()));
	}
	Ok(())
}
