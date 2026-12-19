use std::time::{Duration, Instant};

use crate::{Result, TaskHandle};

const STEP: f32 = 0.01;
const INTERVAL: Duration = Duration::from_millis(250);

/// Maps bytes done onto a slice of a task's progress bar, and publishes at most every 1 % or 250 ms.
pub struct ByteProgress<'a> {
	task: &'a TaskHandle,
	total: u64,
	done: u64,
	start: f32,
	span: f32,
	reported: f32,
	at: Instant,
}

impl<'a> ByteProgress<'a> {
	pub fn new(task: &'a TaskHandle, total: u64) -> Self {
		Self { task, total, done: 0, start: 0.0, span: 1.0, reported: 0.0, at: Instant::now() }
	}

	/// Reports inside `start..end` of the task's bar instead of the whole of it.
	pub fn within(mut self, start: f32, end: f32) -> Self {
		self.start = start;
		self.span = (end - start).max(0.0);
		self.reported = start;
		self
	}

	pub fn set_total(&mut self, total: u64) {
		self.total = total;
	}

	/// Fails once the task is cancelled, so callers can stop between chunks.
	pub fn advance(&mut self, bytes: u64, message: &str) -> Result<()> {
		self.task.check_cancelled()?;
		self.done = self.done.saturating_add(bytes);
		let fraction = self.fraction();
		let moved = fraction - self.reported;
		if moved >= STEP * self.span.max(f32::EPSILON) || (moved > 0.0 && self.at.elapsed() >= INTERVAL) {
			self.emit(fraction, message);
		}
		Ok(())
	}

	pub fn finish(&mut self, message: &str) {
		self.emit(self.start + self.span, message);
	}

	fn fraction(&self) -> f32 {
		let share = if self.total == 0 { 1.0 } else { (self.done as f64 / self.total as f64).min(1.0) as f32 };
		self.start + self.span * share
	}

	fn emit(&mut self, fraction: f32, message: &str) {
		self.reported = fraction;
		self.at = Instant::now();
		self.task.progress(fraction, message);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::{EventBus, TaskRegistry};

	#[test]
	fn reports_inside_its_slice_of_the_bar() {
		let registry = TaskRegistry::new(EventBus::new());
		let task = registry.create("test", "test", None);
		let mut progress = ByteProgress::new(&task, 100).within(0.2, 0.6);
		progress.advance(50, "half").unwrap();
		let record = registry.get(task.id()).unwrap();
		assert!((record.progress - 0.4).abs() < 1e-6);
		progress.finish("done");
		assert!((registry.get(task.id()).unwrap().progress - 0.6).abs() < 1e-6);
	}

	#[test]
	fn stops_once_the_task_is_cancelled() {
		let registry = TaskRegistry::new(EventBus::new());
		let task = registry.create("test", "test", None);
		let mut progress = ByteProgress::new(&task, 100);
		task.cancel();
		assert!(progress.advance(1, "x").is_err());
	}
}
