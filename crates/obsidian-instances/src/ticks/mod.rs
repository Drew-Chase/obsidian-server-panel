//! TPS and MSPT, read over RCON from the server's own commands, with spark as the fallback where the server has none.

mod parse;
mod probe;
mod spark;

use std::collections::VecDeque;

use obsidian_common::{InstanceId, Loader};
use serde::Serialize;
use utoipa::ToSchema;

pub(crate) use parse::{console_tps, is_lag_warning, strip_format};
pub(crate) use spark::{SparkConsole, SparkReading};

const HISTORY_SAMPLES: usize = 120;
const LAG_WINDOW_MS: i64 = 10 * 60 * 1000;
const MAX_MISSES: u8 = 3;
const SPARK_FRESH_MS: i64 = 90 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TickSource {
	TickQuery,
	PaperMspt,
	BukkitTps,
	ForgeTps,
	NeoForgeTps,
	Spark,
}

impl TickSource {
	fn command(self) -> &'static str {
		match self {
			Self::TickQuery => "tick query",
			Self::PaperMspt => "mspt",
			Self::BukkitTps => "tps",
			Self::ForgeTps => "forge tps",
			Self::NeoForgeTps => "neoforge tps",
			Self::Spark => "spark tps",
		}
	}

	fn gives_tps(self) -> bool {
		self != Self::PaperMspt
	}

	fn gives_mspt(self) -> bool {
		self != Self::BukkitTps
	}
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TickStatus {
	#[default]
	Idle,
	Waiting,
	Live,
	NoResponse,
	Unavailable,
	Disabled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MsptStat {
	Average,
	Median,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reading {
	pub tps: Option<f32>,
	pub mspt: Option<f32>,
	pub stat: MsptStat,
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
pub struct TickSample {
	pub at: i64,
	pub tps: Option<f32>,
	pub mspt: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct TickStats {
	pub status: TickStatus,
	pub tps: Option<f32>,
	pub mspt: Option<f32>,
	pub mspt_stat: Option<MsptStat>,
	pub tps_source: Option<TickSource>,
	pub mspt_source: Option<TickSource>,
	/// The last TPS a console `/tps` printed. It stands in when RCON is off.
	pub console_tps: Option<f32>,
	#[schema(value_type = Vec<TickSample>)]
	pub history: VecDeque<TickSample>,
	/// When the server logged "Can't keep up!", in Unix milliseconds.
	#[schema(value_type = Vec<i64>)]
	pub lag_markers: VecDeque<i64>,
}

impl TickStats {
	/// Records one probe. A spark reading from the last 90 s fills whatever the server's own commands left out.
	pub(crate) fn record(&mut self, outcome: &Outcome, spark: Option<SparkReading>, now: i64) {
		let spark = spark.filter(|reading| reading.at >= now - SPARK_FRESH_MS);
		let filled;
		let outcome = match (outcome, spark) {
			(Outcome::Reading(combined), Some(reading)) => {
				filled = Outcome::Reading(combined.with_spark(reading));
				&filled
			}
			(Outcome::Waiting | Outcome::Unavailable, Some(reading)) => {
				filled = Outcome::Reading(Combined::default().with_spark(reading));
				&filled
			}
			_ => outcome,
		};
		self.status = match outcome {
			Outcome::Reading(_) => TickStatus::Live,
			Outcome::NoResponse => TickStatus::NoResponse,
			Outcome::Waiting => TickStatus::Waiting,
			Outcome::Unavailable => TickStatus::Unavailable,
		};
		match outcome {
			Outcome::Reading(combined) => {
				self.tps = combined.tps.map(|(tps, _)| tps);
				self.tps_source = combined.tps.map(|(_, source)| source);
				self.mspt = combined.mspt.map(|(mspt, _, _)| mspt);
				self.mspt_source = combined.mspt.map(|(_, source, _)| source);
				self.mspt_stat = combined.mspt.map(|(_, _, stat)| stat);
			}
			Outcome::NoResponse => {
				self.tps = None;
				self.mspt = None;
			}
			Outcome::Waiting | Outcome::Unavailable => return,
		}
		if self.history.len() == HISTORY_SAMPLES {
			self.history.pop_front();
		}
		self.history.push_back(TickSample { at: now, tps: self.tps, mspt: self.mspt });
	}

	pub(crate) fn mark_lag(&mut self, now: i64) {
		while self.lag_markers.front().is_some_and(|at| *at < now - LAG_WINDOW_MS) {
			self.lag_markers.pop_front();
		}
		self.lag_markers.push_back(now);
	}
}

pub(crate) fn candidates(loader: Loader) -> Vec<TickSource> {
	use TickSource::*;
	match loader {
		Loader::Paper | Loader::Purpur => vec![PaperMspt, BukkitTps, TickQuery],
		Loader::Spigot | Loader::CraftBukkit => vec![BukkitTps, TickQuery],
		Loader::Forge => vec![ForgeTps, TickQuery],
		Loader::NeoForge => vec![NeoForgeTps, TickQuery],
		Loader::Folia | Loader::Vanilla | Loader::Fabric | Loader::Quilt | Loader::Custom => vec![TickQuery],
		Loader::Velocity | Loader::Waterfall | Loader::BungeeCord | Loader::Bedrock => Vec::new(),
	}
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Combined {
	tps: Option<(f32, TickSource)>,
	mspt: Option<(f32, TickSource, MsptStat)>,
}

impl Combined {
	fn with_spark(mut self, reading: SparkReading) -> Self {
		if self.tps.is_none() {
			self.tps = reading.tps.map(|tps| (tps, TickSource::Spark));
		}
		if self.mspt.is_none() {
			self.mspt = reading.mspt.map(|mspt| (mspt, TickSource::Spark, MsptStat::Median));
		}
		self
	}

	/// Whether a metric is still missing, so spark is worth asking.
	pub(crate) fn incomplete(&self) -> bool {
		self.tps.is_none() || self.mspt.is_none()
	}
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Outcome {
	Reading(Combined),
	NoResponse,
	Waiting,
	Unavailable,
}

struct Candidate {
	source: TickSource,
	supported: bool,
	misses: u8,
}

/// The commands to try, in order. A command the server does not know is dropped for the rest of the run.
pub(crate) struct Plan {
	candidates: Vec<Candidate>,
}

impl Plan {
	pub(crate) fn new(sources: Vec<TickSource>) -> Self {
		Self { candidates: sources.into_iter().map(|source| Candidate { source, supported: true, misses: 0 }).collect() }
	}

	/// The first candidate from `from` that can fill a metric `combined` still lacks.
	fn next(&self, from: usize, combined: &Combined) -> Option<usize> {
		(from..self.candidates.len()).find(|index| {
			let candidate = &self.candidates[*index];
			candidate.supported
				&& ((candidate.source.gives_tps() && combined.tps.is_none())
					|| (candidate.source.gives_mspt() && combined.mspt.is_none()))
		})
	}

	fn absorb(&mut self, id: InstanceId, index: usize, reply: &str, combined: &mut Combined) {
		let candidate = &mut self.candidates[index];
		if parse::is_unknown_command(reply) {
			candidate.supported = false;
			return;
		}
		let Some(reading) = parse::reading(candidate.source, reply) else {
			candidate.misses += 1;
			if candidate.misses >= MAX_MISSES {
				candidate.supported = false;
				tracing::warn!(instance = id, command = candidate.source.command(), reply, "dropping a tick command whose reply cannot be read");
			}
			return;
		};
		candidate.misses = 0;
		if combined.tps.is_none() {
			combined.tps = reading.tps.map(|tps| (tps, candidate.source));
		}
		if combined.mspt.is_none() {
			combined.mspt = reading.mspt.map(|mspt| (mspt, candidate.source, reading.stat));
		}
	}

	fn exhausted(&self) -> bool {
		self.candidates.iter().all(|candidate| !candidate.supported)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const PAPER_MSPT: &str = "Server tick times (avg/min/max) from last 5s, 10s, 1m:\n1.5/0.8/3.4, 1.1/0.7/3.5, 1.0/0.6/4.0";
	const BUKKIT_TPS: &str = "TPS from last 1m, 5m, 15m: *20.0, 19.9, 19.8";
	const UNKNOWN: &str = "Unknown or incomplete command, see below for error";

	#[test]
	fn paper_reads_mspt_then_tps_and_stops() {
		let mut plan = Plan::new(candidates(Loader::Paper));
		let mut combined = Combined::default();
		let first = plan.next(0, &combined).unwrap();
		plan.absorb(1, first, PAPER_MSPT, &mut combined);
		let second = plan.next(first + 1, &combined).unwrap();
		assert_eq!(plan.candidates[second].source, TickSource::BukkitTps);
		plan.absorb(1, second, BUKKIT_TPS, &mut combined);
		assert_eq!(plan.next(second + 1, &combined), None);
		assert_eq!(combined.mspt, Some((1.5, TickSource::PaperMspt, MsptStat::Average)));
		assert_eq!(combined.tps, Some((20.0, TickSource::BukkitTps)));
	}

	#[test]
	fn unknown_commands_stay_dropped() {
		let mut plan = Plan::new(candidates(Loader::Spigot));
		let mut combined = Combined::default();
		plan.absorb(1, 0, UNKNOWN, &mut combined);
		assert_eq!(plan.next(0, &combined), Some(1));
		plan.absorb(1, 1, UNKNOWN, &mut combined);
		assert!(plan.exhausted());
	}

	#[test]
	fn a_garbled_reply_is_dropped_after_three_misses() {
		let mut plan = Plan::new(vec![TickSource::TickQuery]);
		let mut combined = Combined::default();
		for _ in 0..MAX_MISSES {
			assert!(!plan.exhausted());
			plan.absorb(1, 0, "something else", &mut combined);
		}
		assert!(plan.exhausted());
	}

	#[test]
	fn history_keeps_gaps_for_timeouts_and_caps_its_length() {
		let mut stats = TickStats::default();
		let combined = Combined { tps: Some((20.0, TickSource::TickQuery)), mspt: Some((4.0, TickSource::TickQuery, MsptStat::Average)) };
		for at in 0..HISTORY_SAMPLES as i64 {
			stats.record(&Outcome::Reading(combined), None, at);
		}
		stats.record(&Outcome::NoResponse, None, 999);
		assert_eq!(stats.status, TickStatus::NoResponse);
		assert_eq!(stats.history.len(), HISTORY_SAMPLES);
		assert_eq!(stats.history.back().map(|sample| (sample.tps, sample.mspt)), Some((None, None)));
		stats.record(&Outcome::Waiting, None, 1000);
		assert_eq!(stats.history.len(), HISTORY_SAMPLES);
	}

	#[test]
	fn a_fresh_spark_reading_fills_missing_metrics() {
		let spark = SparkReading { tps: Some(19.0), mspt: Some(30.0), at: 0 };
		let tps_only = Combined { tps: Some((20.0, TickSource::BukkitTps)), mspt: None };
		let mut stats = TickStats::default();
		stats.record(&Outcome::Reading(tps_only), Some(spark), 5_000);
		assert_eq!((stats.tps, stats.tps_source), (Some(20.0), Some(TickSource::BukkitTps)));
		assert_eq!((stats.mspt, stats.mspt_source, stats.mspt_stat), (Some(30.0), Some(TickSource::Spark), Some(MsptStat::Median)));
		stats.record(&Outcome::Unavailable, Some(spark), 5_000);
		assert_eq!(stats.status, TickStatus::Live);
		stats.record(&Outcome::Unavailable, Some(spark), SPARK_FRESH_MS + 1);
		assert_eq!(stats.status, TickStatus::Unavailable);
	}

	#[test]
	fn lag_markers_keep_ten_minutes() {
		let mut stats = TickStats::default();
		stats.mark_lag(0);
		stats.mark_lag(LAG_WINDOW_MS + 1);
		assert_eq!(stats.lag_markers, VecDeque::from([LAG_WINDOW_MS + 1]));
	}
}
