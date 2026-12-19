use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, NaiveTime, Utc, Weekday};
use chrono_tz::{America::New_York, UTC};
use obsidian_common::{EventBus, InstanceId, Paths, Result};
use obsidian_db::Db;

use crate::model::{Action, ChainCondition, IntervalUnit, MissedPolicy, Schedule, Step, Trigger};
use crate::{ActionExecutor, FailureNotifier, RunStatus, Scheduler, describe, next_runs_after};

fn schedule(trigger: Trigger) -> Schedule {
	Schedule {
		name: "test".into(),
		enabled: true,
		notify_on_failure: true,
		trigger,
		steps: vec![Step { action: Action::Backup, delay_secs: 0, only_if_running: false, continue_on_failure: false }],
		missed: MissedPolicy::Skip,
	}
}

fn at(time: &str) -> DateTime<Utc> {
	time.parse().expect("valid timestamp")
}

fn four_am() -> NaiveTime {
	NaiveTime::from_hms_opt(4, 0, 0).expect("valid time")
}

#[test]
fn weekly_runs_on_listed_days() {
	let weekly = schedule(Trigger::Weekly { days: vec![Weekday::Mon, Weekday::Wed], time: four_am() });
	let runs = next_runs_after(&weekly, UTC, at("2026-11-21T00:00:00Z"), 3);
	let runs: Vec<String> = runs.iter().map(|run| run.to_rfc3339()).collect();
	assert_eq!(
		runs,
		[
			"2026-11-23T04:00:00+00:00",
			"2026-11-25T04:00:00+00:00",
			"2026-11-30T04:00:00+00:00",
		]
	);
	assert_eq!(describe(&weekly), "Every Mon & Wed at 4:00 AM: back up");
}

#[test]
fn daily_respects_time_zone() {
	let daily = schedule(Trigger::Daily { time: four_am() });
	let runs = next_runs_after(&daily, New_York, at("2026-11-21T12:00:00Z"), 1);
	assert_eq!(runs[0].to_rfc3339(), "2026-11-22T04:00:00-05:00");
}

#[test]
fn interval_advances_from_the_last_run() {
	let every = schedule(Trigger::Interval { every: 30, unit: IntervalUnit::Minutes });
	let runs = next_runs_after(&every, UTC, at("2026-11-21T12:00:00Z"), 2);
	assert_eq!(runs[0].to_rfc3339(), "2026-11-21T12:30:00+00:00");
	assert_eq!(runs[1].to_rfc3339(), "2026-11-21T13:00:00+00:00");
	assert_eq!(describe(&every), "Every 30 minutes: back up");
}

#[test]
fn monthly_skips_months_without_the_day() {
	let monthly = schedule(Trigger::Monthly { day: 31, time: four_am() });
	let runs = next_runs_after(&monthly, UTC, at("2026-02-01T00:00:00Z"), 1);
	assert_eq!(runs[0].to_rfc3339(), "2026-03-31T04:00:00+00:00");
	assert_eq!(describe(&monthly), "On the 31st of every month at 4:00 AM: back up");
}

#[test]
fn event_triggers_have_no_calendar_runs() {
	let on_start = schedule(Trigger::OnStart);
	assert!(next_runs_after(&on_start, UTC, at("2026-11-21T00:00:00Z"), 3).is_empty());
	assert_eq!(describe(&on_start), "When the server starts: back up");
}

#[test]
fn validation_rejects_zero_interval() {
	let invalid = schedule(Trigger::Interval { every: 0, unit: IntervalUnit::Hours });
	assert!(invalid.validate().is_err());
	let valid = schedule(Trigger::Interval { every: 2, unit: IntervalUnit::Hours });
	assert!(valid.validate().is_ok());
}

#[derive(Default)]
struct Recorder(Mutex<Vec<String>>);

#[async_trait]
impl ActionExecutor for Recorder {
	async fn execute(&self, _instance: InstanceId, _schedule: &str, step: &Step) -> Result<()> {
		self.0.lock().expect("recorder lock").push(format!("{:?}", step.action));
		Ok(())
	}

	async fn is_running(&self, _instance: InstanceId) -> Result<bool> {
		Ok(true)
	}
}

#[tokio::test]
async fn schedules_persist_and_record_runs() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path())?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')")
		.execute(db.pool())
		.await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;

	let recorder = Arc::new(Recorder::default());
	let scheduler = Arc::new(Scheduler::new(db, EventBus::new(), recorder.clone(), Arc::new(Notices::default()), UTC));
	let hourly = schedule(Trigger::Interval { every: 1, unit: IntervalUnit::Hours });
	let created = scheduler.create(1, hourly).await?;
	assert!(created.next_run_at.is_some());
	assert_eq!(created.description, "Every hour: back up");

	scheduler.run_now(created.id).await?;
	tokio::time::sleep(Duration::from_millis(300)).await;
	let runs = scheduler.runs(created.id, 10).await?;
	assert_eq!(runs.len(), 1);
	assert_eq!(runs[0].status, RunStatus::Succeeded);
	assert_eq!(recorder.0.lock().expect("recorder lock").len(), 1);

	let mut disabled = created.schedule.clone();
	disabled.enabled = false;
	let updated = scheduler.update(created.id, disabled).await?;
	assert!(updated.next_run_at.is_none());

	scheduler.delete(created.id).await?;
	assert!(scheduler.list(1).await?.is_empty());
	Ok(())
}

#[derive(Default)]
struct Notices(Mutex<Vec<(i64, String, String)>>);

#[async_trait]
impl FailureNotifier for Notices {
	async fn run_failed(&self, user: i64, title: &str, body: &str) {
		self.0.lock().expect("notices lock").push((user, title.into(), body.into()));
	}
}

#[derive(Default)]
struct Flaky {
	ran: Mutex<Vec<String>>,
	fail: Mutex<bool>,
}

#[async_trait]
impl ActionExecutor for Flaky {
	async fn execute(&self, _instance: InstanceId, _schedule: &str, step: &Step) -> Result<()> {
		self.ran.lock().expect("ran lock").push(format!("{:?}", step.action));
		if matches!(step.action, Action::Stop) && *self.fail.lock().expect("fail lock") {
			return Err(obsidian_common::CommonError::Other("boom".into()));
		}
		Ok(())
	}

	async fn is_running(&self, _instance: InstanceId) -> Result<bool> {
		Ok(true)
	}
}

struct Harness {
	scheduler: Arc<Scheduler>,
	executor: Arc<Flaky>,
	notices: Arc<Notices>,
	_dir: tempfile::TempDir,
}

async fn harness() -> Result<Harness> {
	let dir = tempfile::tempdir()?;
	let db = Db::open(&Paths::new(dir.path())?).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	for id in [1, 2] {
		sqlx::query(
			"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
			 VALUES (?, 1, 'survival', 'vanilla', '1.21.4', 'instances/x')",
		)
		.bind(id)
		.execute(db.pool())
		.await?;
	}
	let executor = Arc::new(Flaky::default());
	let notices = Arc::new(Notices::default());
	let scheduler = Arc::new(Scheduler::new(db, EventBus::new(), executor.clone(), notices.clone(), UTC));
	Ok(Harness { scheduler, executor, notices, _dir: dir })
}

fn step(action: Action, continue_on_failure: bool) -> Step {
	Step { action, delay_secs: 0, only_if_running: false, continue_on_failure }
}

async fn finished_runs(scheduler: &Scheduler, id: i64, count: usize) -> Vec<crate::ScheduleRun> {
	for _ in 0..100 {
		let runs = scheduler.runs(id, 20).await.expect("runs");
		if runs.len() >= count && !scheduler.is_busy(id) && runs.iter().all(|run| run.status != RunStatus::Running) {
			return runs;
		}
		tokio::time::sleep(Duration::from_millis(50)).await;
	}
	panic!("schedule {id} did not finish {count} runs");
}

fn chained(follows: i64, condition: ChainCondition) -> Schedule {
	schedule(Trigger::AfterSchedule { schedule_id: follows, condition })
}

#[tokio::test]
async fn failed_steps_stop_the_run_unless_they_continue() -> Result<()> {
	let h = harness().await?;
	*h.executor.fail.lock().expect("fail lock") = true;
	let mut stopping = schedule(Trigger::OnStart);
	stopping.steps = vec![step(Action::Stop, false), step(Action::Start, false)];
	let strict = h.scheduler.create(1, stopping).await?;
	h.scheduler.run_now(strict.id).await?;
	let runs = finished_runs(&h.scheduler, strict.id, 1).await;
	assert_eq!(runs[0].status, RunStatus::Failed);
	assert_eq!(*h.executor.ran.lock().expect("ran lock"), ["Stop"]);

	h.executor.ran.lock().expect("ran lock").clear();
	let mut lenient = schedule(Trigger::OnStart);
	lenient.steps = vec![step(Action::Stop, true), step(Action::Start, false)];
	let lenient = h.scheduler.create(1, lenient).await?;
	h.scheduler.run_now(lenient.id).await?;
	let runs = finished_runs(&h.scheduler, lenient.id, 1).await;
	assert_eq!(runs[0].status, RunStatus::Failed);
	assert!(runs[0].message.contains("boom") && runs[0].message.contains("start: ok"));
	assert_eq!(*h.executor.ran.lock().expect("ran lock"), ["Stop", "Start"]);
	Ok(())
}

#[tokio::test]
async fn a_schedule_starts_the_ones_that_follow_it() -> Result<()> {
	let h = harness().await?;
	let first = h.scheduler.create(1, schedule(Trigger::OnStart)).await?;
	let on_success = h.scheduler.create(1, chained(first.id, ChainCondition::Succeeded)).await?;
	let on_failure = h.scheduler.create(1, chained(first.id, ChainCondition::Failed)).await?;
	assert_eq!(on_success.description, "After \"test\" succeeds: back up");
	assert!(on_success.next_run_at.is_none());

	h.scheduler.run_now(first.id).await?;
	finished_runs(&h.scheduler, on_success.id, 1).await;
	finished_runs(&h.scheduler, first.id, 1).await;
	assert!(h.scheduler.runs(on_failure.id, 5).await?.is_empty());

	*h.executor.fail.lock().expect("fail lock") = true;
	let mut failing = schedule(Trigger::OnStop);
	failing.steps = vec![step(Action::Stop, false)];
	h.scheduler.update(first.id, failing).await?;
	h.scheduler.run_now(first.id).await?;
	finished_runs(&h.scheduler, on_failure.id, 1).await;
	assert_eq!(h.scheduler.runs(on_success.id, 5).await?.len(), 1);
	Ok(())
}

#[tokio::test]
async fn chains_reject_loops_and_other_servers() -> Result<()> {
	let h = harness().await?;
	let first = h.scheduler.create(1, schedule(Trigger::OnStart)).await?;
	let second = h.scheduler.create(1, chained(first.id, ChainCondition::Finished)).await?;
	assert!(h.scheduler.update(first.id, chained(second.id, ChainCondition::Finished)).await.is_err());
	assert!(h.scheduler.update(first.id, chained(first.id, ChainCondition::Finished)).await.is_err());
	assert!(h.scheduler.create(2, chained(first.id, ChainCondition::Finished)).await.is_err());
	assert!(h.scheduler.create(1, chained(9_999, ChainCondition::Finished)).await.is_err());

	h.scheduler.delete(first.id).await?;
	let orphan = h.scheduler.get(second.id).await?;
	assert!(!orphan.schedule.enabled);
	Ok(())
}

#[tokio::test]
async fn duplicates_are_named_apart_and_start_disabled() -> Result<()> {
	let h = harness().await?;
	let original = h.scheduler.create(1, schedule(Trigger::Daily { time: four_am() })).await?;
	let first = h.scheduler.duplicate(original.id).await?;
	let second = h.scheduler.duplicate(original.id).await?;
	assert_eq!(first.schedule.name, "test (copy)");
	assert_eq!(second.schedule.name, "test (copy 2)");
	assert!(!first.schedule.enabled && first.next_run_at.is_none());
	assert_eq!(first.instance_id, 1);
	Ok(())
}

#[test]
fn copy_names_fit_the_name_limit() {
	let long = "x".repeat(64);
	let name = crate::chain::copy_name(&long, []);
	assert_eq!(name.len(), 64);
	assert!(name.ends_with(" (copy)"));
}

#[tokio::test]
async fn failures_notify_the_owner_once_per_streak() -> Result<()> {
	let h = harness().await?;
	*h.executor.fail.lock().expect("fail lock") = true;
	let mut failing = schedule(Trigger::OnStart);
	failing.steps = vec![step(Action::Stop, false)];
	let record = h.scheduler.create(1, failing.clone()).await?;
	h.scheduler.run_now(record.id).await?;
	finished_runs(&h.scheduler, record.id, 1).await;
	h.scheduler.run_now(record.id).await?;
	finished_runs(&h.scheduler, record.id, 2).await;
	{
		let notices = h.notices.0.lock().expect("notices lock");
		assert_eq!(notices.len(), 1);
		assert_eq!(notices[0].0, 1);
		assert_eq!(notices[0].1, "Schedule \"test\" failed on survival");
		assert!(notices[0].2.contains("boom"));
	}

	*h.executor.fail.lock().expect("fail lock") = false;
	h.scheduler.run_now(record.id).await?;
	finished_runs(&h.scheduler, record.id, 3).await;
	*h.executor.fail.lock().expect("fail lock") = true;
	h.scheduler.run_now(record.id).await?;
	finished_runs(&h.scheduler, record.id, 4).await;
	assert_eq!(h.notices.0.lock().expect("notices lock").len(), 2);

	failing.notify_on_failure = false;
	let quiet = h.scheduler.create(1, failing).await?;
	h.scheduler.run_now(quiet.id).await?;
	finished_runs(&h.scheduler, quiet.id, 1).await;
	assert_eq!(h.notices.0.lock().expect("notices lock").len(), 2);
	Ok(())
}

async fn scheduler_with_instance(recorder: Arc<Recorder>) -> Result<(tempfile::TempDir, Arc<Scheduler>)> {
	let dir = tempfile::tempdir()?;
	let db = Db::open(&Paths::new(dir.path())?).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;
	Ok((dir, Arc::new(Scheduler::new(db, EventBus::new(), recorder, Arc::new(Notices::default()), UTC))))
}

async fn overdue(scheduler: &Scheduler, id: i64, hours_ago: i64) -> Result<()> {
	let due = (Utc::now() - chrono::TimeDelta::hours(hours_ago)).timestamp();
	sqlx::query("UPDATE schedules SET next_run_at = ? WHERE id = ?").bind(due).bind(id).execute(scheduler.db_pool()).await?;
	Ok(())
}

#[tokio::test]
async fn missed_run_is_skipped_and_recorded() -> Result<()> {
	let recorder = Arc::new(Recorder::default());
	let (_dir, scheduler) = scheduler_with_instance(recorder.clone()).await?;
	let daily = scheduler.create(1, schedule(Trigger::Daily { time: four_am() })).await?;
	overdue(&scheduler, daily.id, 5).await?;

	scheduler.fire_due().await;
	tokio::time::sleep(Duration::from_millis(200)).await;

	let runs = scheduler.runs(daily.id, 10).await?;
	assert_eq!(runs.len(), 1);
	assert_eq!(runs[0].status, RunStatus::Missed);
	assert!(runs[0].message.ends_with("skipped"));
	assert!(recorder.0.lock().expect("recorder lock").is_empty());
	let record = scheduler.get(daily.id).await?;
	assert!(record.schedule.enabled && !record.expired);
	assert!(record.next_run_at.is_some_and(|next| next > Utc::now()));
	Ok(())
}

#[tokio::test]
async fn missed_run_can_run_late() -> Result<()> {
	let recorder = Arc::new(Recorder::default());
	let (_dir, scheduler) = scheduler_with_instance(recorder.clone()).await?;
	let mut late = schedule(Trigger::Daily { time: four_am() });
	late.missed = MissedPolicy::RunLate;
	let daily = scheduler.create(1, late).await?;
	overdue(&scheduler, daily.id, 5).await?;

	scheduler.fire_due().await;
	tokio::time::sleep(Duration::from_millis(300)).await;

	let runs = scheduler.runs(daily.id, 10).await?;
	assert_eq!(runs.len(), 1);
	assert_eq!(runs[0].status, RunStatus::Succeeded);
	assert!(runs[0].message.contains("ran late"));
	assert_eq!(recorder.0.lock().expect("recorder lock").len(), 1);
	Ok(())
}

#[tokio::test]
async fn missed_one_off_expires_or_runs_late() -> Result<()> {
	let recorder = Arc::new(Recorder::default());
	let (_dir, scheduler) = scheduler_with_instance(recorder.clone()).await?;
	let future = (Utc::now() + chrono::TimeDelta::days(1)).naive_utc();
	let skipped = scheduler.create(1, schedule(Trigger::Once { at: future })).await?;
	let mut late_schedule = schedule(Trigger::Once { at: future });
	late_schedule.missed = MissedPolicy::RunLate;
	let late = scheduler.create(1, late_schedule).await?;
	overdue(&scheduler, skipped.id, 5).await?;
	overdue(&scheduler, late.id, 5).await?;

	scheduler.fire_due().await;
	tokio::time::sleep(Duration::from_millis(300)).await;

	let expired = scheduler.get(skipped.id).await?;
	assert!(expired.expired && !expired.schedule.enabled && expired.next_run_at.is_none());
	assert_eq!(scheduler.runs(skipped.id, 10).await?[0].status, RunStatus::Missed);
	let ran = scheduler.get(late.id).await?;
	assert!(!ran.expired && !ran.schedule.enabled);
	assert_eq!(scheduler.runs(late.id, 10).await?[0].status, RunStatus::Succeeded);
	Ok(())
}

#[tokio::test]
async fn past_one_off_is_rejected() -> Result<()> {
	let (_dir, scheduler) = scheduler_with_instance(Arc::new(Recorder::default())).await?;
	let past = (Utc::now() - chrono::TimeDelta::hours(1)).naive_utc();
	assert!(scheduler.create(1, schedule(Trigger::Once { at: past })).await.is_err());
	Ok(())
}

#[tokio::test]
async fn startup_keeps_overdue_and_interval_runs() -> Result<()> {
	let (_dir, scheduler) = scheduler_with_instance(Arc::new(Recorder::default())).await?;
	let daily = scheduler.create(1, schedule(Trigger::Daily { time: four_am() })).await?;
	let hourly = scheduler.create(1, schedule(Trigger::Interval { every: 1, unit: IntervalUnit::Hours })).await?;
	overdue(&scheduler, daily.id, 5).await?;
	let hourly_next = scheduler.get(hourly.id).await?.next_run_at;
	let daily_due = scheduler.get(daily.id).await?.next_run_at;

	tokio::time::sleep(Duration::from_millis(1100)).await;
	scheduler.refresh(true).await?;

	assert_eq!(scheduler.get(daily.id).await?.next_run_at, daily_due);
	assert_eq!(scheduler.get(hourly.id).await?.next_run_at, hourly_next);
	Ok(())
}

#[derive(Default)]
struct Suspended(Recorder);

#[async_trait]
impl ActionExecutor for Suspended {
	async fn execute(&self, instance: InstanceId, schedule: &str, step: &Step) -> Result<()> {
		self.0.execute(instance, schedule, step).await
	}

	async fn is_running(&self, _instance: InstanceId) -> Result<bool> {
		Ok(false)
	}

	async fn is_suspended(&self, _instance: InstanceId) -> Result<bool> {
		Ok(true)
	}
}

#[tokio::test]
async fn suspended_servers_skip_their_schedules() -> Result<()> {
	let dir = tempfile::tempdir()?;
	let paths = Paths::new(dir.path())?;
	let db = Db::open(&paths).await?;
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'hash')").execute(db.pool()).await?;
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) \
		 VALUES (1, 1, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.execute(db.pool())
	.await?;
	let executor = Arc::new(Suspended::default());
	let scheduler = Arc::new(Scheduler::new(db, EventBus::new(), executor.clone(), Arc::new(Notices::default()), UTC));
	let created = scheduler.create(1, schedule(Trigger::Interval { every: 1, unit: IntervalUnit::Hours })).await?;
	scheduler.run_now(created.id).await?;
	tokio::time::sleep(Duration::from_millis(300)).await;
	let runs = scheduler.runs(created.id, 10).await?;
	assert_eq!(runs.len(), 1);
	assert_eq!(runs[0].status, RunStatus::Missed);
	assert!(runs[0].message.contains("suspended"));
	assert!(executor.0.0.lock().expect("recorder lock").is_empty());
	Ok(())
}
