//! spark answers `spark tps` on a worker thread after RCON has already replied, so its output only reaches the console.
//! The reader follows those lines, and the probe hides the ones its own polls cause.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use regex::Regex;

use super::parse::message;

const MARK: &str = "[⚡]";
/// spark prints within milliseconds, so lines after this belong to someone else's `/spark tps`.
const HIDE_WINDOW: Duration = Duration::from_secs(5);

static FIRST_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*?([0-9]+(?:\.[0-9]+)?)").expect("valid regex"));
static DURATIONS: LazyLock<Regex> = LazyLock::new(|| {
	Regex::new(r"([0-9]+(?:\.[0-9]+)?)/([0-9]+(?:\.[0-9]+)?)/([0-9]+(?:\.[0-9]+)?)/([0-9]+(?:\.[0-9]+)?)").expect("valid regex")
});

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SparkReading {
	pub tps: Option<f32>,
	/// The median of the last 10 s, the only tick time spark prints.
	pub mspt: Option<f32>,
	pub at: i64,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Expect {
	#[default]
	Header,
	Tps,
	Durations,
}

#[derive(Debug, Default)]
pub(crate) struct SparkConsole {
	expect: Expect,
	tps: Option<f32>,
	hide_until: Option<Instant>,
	pub last: Option<SparkReading>,
}

impl SparkConsole {
	pub fn expect_poll(&mut self) {
		self.hide_until = Some(Instant::now() + HIDE_WINDOW);
	}

	/// Follows one console line, and reports whether the probe's own poll printed it.
	pub fn observe(&mut self, line: &str, now: i64) -> bool {
		let message = message(line);
		let Some(body) = message.strip_prefix(MARK).map(str::trim) else {
			self.expect = Expect::Header;
			return false;
		};
		match self.expect {
			Expect::Tps => {
				self.tps = FIRST_NUMBER.captures(body).and_then(|captures| captures[1].parse().ok());
				self.expect = Expect::Header;
			}
			Expect::Durations => {
				let mspt = DURATIONS.captures(body).and_then(|captures| captures[2].parse().ok());
				self.last = Some(SparkReading { tps: self.tps.take(), mspt, at: now });
				self.expect = Expect::Header;
			}
			Expect::Header if body.starts_with("TPS from last") => self.expect = Expect::Tps,
			Expect::Header if body.starts_with("Tick durations") => self.expect = Expect::Durations,
			Expect::Header => {}
		}
		self.hide_until.is_some_and(|until| Instant::now() < until)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Captured from spark 1.10.58 on a Fabric 1.20.4 server after `spark tps` over RCON.
	const FABRIC_1_20_4_SPARK: &[&str] = &[
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡] TPS from last 5s, 10s, 1m, 5m, 15m:",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡]  *20.0, *20.0, *20.0, *20.0, *20.0",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡] ",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡] Tick durations (min/med/95%ile/max ms) from last 10s, 1m:",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡]  0.4/1.5/5.6/11.0;  0.4/1.8/11.3/117.5",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡] ",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡] CPU usage from last 10s, 1m, 15m:",
		"[21:45:55] [spark-worker-pool-1-thread-1/INFO]: [⚡]  5%, 16%, 16%  (system)",
	];

	#[test]
	fn reads_tps_and_the_median_tick_time() {
		let mut spark = SparkConsole::default();
		for line in FABRIC_1_20_4_SPARK {
			spark.observe(line, 7);
		}
		assert_eq!(spark.last, Some(SparkReading { tps: Some(20.0), mspt: Some(1.5), at: 7 }));
	}

	#[test]
	fn hides_only_lines_right_after_its_own_poll() {
		let mut spark = SparkConsole::default();
		assert!(!spark.observe(FABRIC_1_20_4_SPARK[0], 0));
		spark.expect_poll();
		assert!(spark.observe(FABRIC_1_20_4_SPARK[1], 0));
		assert!(!spark.observe("[21:45:55] [Server thread/INFO]: Done (3.2s)!", 0));
	}

	#[test]
	fn ignores_players_quoting_spark() {
		let mut spark = SparkConsole::default();
		spark.observe("[21:45:55] [Server thread/INFO]: <Bob> [⚡] Tick durations (min/med/95%ile/max ms) from last 10s, 1m:", 0);
		spark.observe("[21:45:55] [Server thread/INFO]: <Bob> [⚡] 900/900/900/900", 0);
		assert_eq!(spark.last, None);
	}
}
