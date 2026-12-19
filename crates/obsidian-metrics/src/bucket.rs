use crate::tiers::{MINUTE, floor};

/// One minute of samples for one server, as written to the finest tier.
#[derive(Debug, Clone, PartialEq)]
pub struct Bucket {
	pub at: i64,
	pub samples: u32,
	pub cpu_avg: f32,
	pub cpu_max: f32,
	pub memory_avg: u64,
	pub memory_max: u64,
	pub players_avg: Option<f32>,
	pub players_max: Option<u32>,
	pub tps_avg: Option<f32>,
	pub tps_min: Option<f32>,
	pub mspt_avg: Option<f32>,
	pub mspt_max: Option<f32>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Series {
	sum: f64,
	count: u32,
	low: f64,
	high: f64,
}

impl Series {
	fn push(&mut self, value: f64) {
		if self.count == 0 {
			(self.low, self.high) = (value, value);
		} else {
			self.low = self.low.min(value);
			self.high = self.high.max(value);
		}
		self.sum += value;
		self.count += 1;
	}

	fn mean(&self) -> Option<f64> {
		(self.count > 0).then(|| self.sum / f64::from(self.count))
	}

	fn low(&self) -> Option<f64> {
		(self.count > 0).then_some(self.low)
	}

	fn high(&self) -> Option<f64> {
		(self.count > 0).then_some(self.high)
	}
}

/// Collects a running server's samples into minute buckets. A bucket is finished once a sample, or
/// [`Accumulator::take_finished`], arrives in a later minute.
#[derive(Debug, Default)]
pub struct Accumulator {
	minute: Option<i64>,
	cpu: Series,
	memory: Series,
	players: Series,
	tps: Series,
	mspt: Series,
	finished: Vec<Bucket>,
}

impl Accumulator {
	pub fn resources(&mut self, now: i64, cpu_percent: f32, memory_bytes: u64) {
		self.roll(now);
		self.cpu.push(f64::from(cpu_percent));
		self.memory.push(memory_bytes as f64);
	}

	pub fn players(&mut self, now: i64, online: u32) {
		self.roll(now);
		self.players.push(f64::from(online));
	}

	pub fn ticks(&mut self, now: i64, tps: Option<f32>, mspt: Option<f32>) {
		self.roll(now);
		if let Some(tps) = tps {
			self.tps.push(f64::from(tps));
		}
		if let Some(mspt) = mspt {
			self.mspt.push(f64::from(mspt));
		}
	}

	/// The buckets of every minute before `now` that has not been taken yet.
	pub fn take_finished(&mut self, now: i64) -> Vec<Bucket> {
		self.roll(now);
		std::mem::take(&mut self.finished)
	}

	fn roll(&mut self, now: i64) {
		let minute = floor(now, MINUTE);
		if self.minute == Some(minute) {
			return;
		}
		if let Some(bucket) = self.bucket() {
			self.finished.push(bucket);
		}
		*self = Self { minute: Some(minute), finished: std::mem::take(&mut self.finished), ..Self::default() };
	}

	/// A minute without a resource sample is dropped: the process was gone, so the other readings mean nothing.
	fn bucket(&self) -> Option<Bucket> {
		let at = self.minute?;
		let cpu_avg = self.cpu.mean()? as f32;
		Some(Bucket {
			at,
			samples: self.cpu.count,
			cpu_avg,
			cpu_max: self.cpu.high().unwrap_or_default() as f32,
			memory_avg: self.memory.mean().unwrap_or_default() as u64,
			memory_max: self.memory.high().unwrap_or_default() as u64,
			players_avg: self.players.mean().map(|mean| mean as f32),
			players_max: self.players.high().map(|high| high as u32),
			tps_avg: self.tps.mean().map(|mean| mean as f32),
			tps_min: self.tps.low().map(|low| low as f32),
			mspt_avg: self.mspt.mean().map(|mean| mean as f32),
			mspt_max: self.mspt.high().map(|high| high as f32),
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_minute_is_finished_once_the_next_one_starts() {
		let mut accumulator = Accumulator::default();
		accumulator.resources(120, 10.0, 1000);
		accumulator.resources(150, 30.0, 3000);
		accumulator.players(150, 2);
		accumulator.players(170, 4);
		accumulator.ticks(155, Some(20.0), Some(10.0));
		accumulator.ticks(160, Some(18.0), None);
		assert!(accumulator.take_finished(179).is_empty());
		let finished = accumulator.take_finished(180);
		assert_eq!(
			finished,
			vec![Bucket {
				at: 120,
				samples: 2,
				cpu_avg: 20.0,
				cpu_max: 30.0,
				memory_avg: 2000,
				memory_max: 3000,
				players_avg: Some(3.0),
				players_max: Some(4),
				tps_avg: Some(19.0),
				tps_min: Some(18.0),
				mspt_avg: Some(10.0),
				mspt_max: Some(10.0),
			}]
		);
		assert!(accumulator.take_finished(240).is_empty());
	}

	#[test]
	fn a_minute_without_resource_samples_is_dropped() {
		let mut accumulator = Accumulator::default();
		accumulator.ticks(60, Some(20.0), Some(5.0));
		assert!(accumulator.take_finished(120).is_empty());
	}

	#[test]
	fn missing_readings_stay_empty() {
		let mut accumulator = Accumulator::default();
		accumulator.resources(0, 5.0, 10);
		let bucket = accumulator.take_finished(60).pop().expect("bucket");
		assert_eq!((bucket.players_avg, bucket.tps_avg, bucket.mspt_max), (None, None, None));
	}
}
