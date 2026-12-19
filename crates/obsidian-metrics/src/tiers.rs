pub const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Most points a history answer aims for. A range that needs more falls back to a coarser tier.
pub const MAX_POINTS: i64 = 1500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier {
	/// Bucket width in seconds.
	pub resolution: i64,
	/// How long buckets of this width are kept, in seconds.
	pub retention: i64,
}

/// Finest first. Every tier is rolled up from the one before it.
pub const TIERS: [Tier; 3] = [
	Tier { resolution: MINUTE, retention: 2 * DAY },
	Tier { resolution: 10 * MINUTE, retention: 14 * DAY },
	Tier { resolution: HOUR, retention: 90 * DAY },
];

/// The longest range history covers, in seconds.
pub const LONGEST: i64 = TIERS[TIERS.len() - 1].retention;

/// The finest tier that still holds `from` and answers `from..to` in at most [`MAX_POINTS`] points.
pub fn pick(from: i64, to: i64, now: i64) -> usize {
	TIERS
		.iter()
		.position(|tier| from >= now - tier.retention && (to - from) / tier.resolution <= MAX_POINTS)
		.unwrap_or(TIERS.len() - 1)
}

/// The start of the period of `resolution` that holds `at`.
pub fn floor(at: i64, resolution: i64) -> i64 {
	at - at.rem_euclid(resolution)
}

#[cfg(test)]
mod tests {
	use super::*;

	const NOW: i64 = 100 * DAY;

	#[test]
	fn short_ranges_use_minutes() {
		assert_eq!(pick(NOW - HOUR, NOW, NOW), 0);
		assert_eq!(pick(NOW - DAY, NOW, NOW), 0);
	}

	#[test]
	fn longer_ranges_fall_back_to_coarser_tiers() {
		assert_eq!(pick(NOW - 2 * DAY, NOW, NOW), 1);
		assert_eq!(pick(NOW - 7 * DAY, NOW, NOW), 1);
		assert_eq!(pick(NOW - 30 * DAY, NOW, NOW), 2);
		assert_eq!(pick(NOW - 400 * DAY, NOW, NOW), 2);
	}

	#[test]
	fn a_start_past_the_retention_uses_a_tier_that_still_holds_it() {
		assert_eq!(pick(NOW - 3 * DAY, NOW - 3 * DAY + HOUR, NOW), 1);
		assert_eq!(pick(NOW - 20 * DAY, NOW - 20 * DAY + HOUR, NOW), 2);
	}

	#[test]
	fn floor_rounds_down_to_the_period() {
		assert_eq!(floor(125, MINUTE), 120);
		assert_eq!(floor(-5, MINUTE), -60);
	}
}
