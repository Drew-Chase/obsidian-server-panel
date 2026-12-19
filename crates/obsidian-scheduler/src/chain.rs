use std::collections::HashSet;

use obsidian_common::{CommonError, InstanceId, Result};
use sqlx::SqlitePool;

use crate::model::{MAX_NAME_LEN, Schedule, Trigger};
use crate::store::{self, ScheduleRecord};

const COPY_SUFFIX: &str = "copy";

pub(crate) fn follows(record: &ScheduleRecord, target: i64) -> bool {
	matches!(record.schedule.trigger, Trigger::AfterSchedule { schedule_id, .. } if schedule_id == target)
}

pub(crate) async fn validate(pool: &SqlitePool, instance: InstanceId, own: Option<i64>, schedule: &Schedule) -> Result<()> {
	let Trigger::AfterSchedule { schedule_id, .. } = schedule.trigger else { return Ok(()) };
	let invalid = |message: &str| CommonError::Invalid(message.into());
	let mut current = store::get(pool, schedule_id)
		.await
		.map_err(|_| invalid("the schedule to follow no longer exists"))?;
	if current.instance_id != instance {
		return Err(invalid("a schedule can only follow another schedule of the same server"));
	}
	let mut visited = HashSet::new();
	loop {
		if Some(current.id) == own {
			return Err(invalid("schedules cannot follow each other in a circle"));
		}
		let Trigger::AfterSchedule { schedule_id, .. } = current.schedule.trigger else { return Ok(()) };
		if !visited.insert(current.id) {
			return Ok(());
		}
		match store::get(pool, schedule_id).await {
			Ok(next) => current = next,
			Err(_) => return Ok(()),
		}
	}
}

pub(crate) fn copy_name<'a>(name: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
	let taken: HashSet<&str> = existing.into_iter().collect();
	let base = name.trim();
	for attempt in 1.. {
		let suffix = if attempt == 1 { format!(" ({COPY_SUFFIX})") } else { format!(" ({COPY_SUFFIX} {attempt})") };
		let mut stem = base.to_owned();
		while stem.len() + suffix.len() > MAX_NAME_LEN {
			stem.pop();
		}
		let candidate = format!("{}{suffix}", stem.trim_end());
		if !taken.contains(candidate.as_str()) {
			return candidate;
		}
	}
	unreachable!("an unused copy name always exists")
}
