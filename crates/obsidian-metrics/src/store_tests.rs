use super::*;
use crate::tiers::MINUTE;

const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const NOW: i64 = 100 * DAY;

fn bucket(at: i64, samples: u32, cpu: f32, tps: Option<f32>) -> Bucket {
	Bucket {
		at,
		samples,
		cpu_avg: cpu,
		cpu_max: cpu,
		memory_avg: 1000 * u64::from(samples),
		memory_max: 1000 * u64::from(samples),
		players_avg: None,
		players_max: None,
		tps_avg: tps,
		tps_min: tps,
		mspt_avg: None,
		mspt_max: None,
	}
}

async fn store() -> (MetricsStore, tempfile::TempDir) {
	let dir = tempfile::tempdir().expect("tempdir");
	let store = MetricsStore::open(&dir.path().join("metrics.db")).await.expect("open");
	(store, dir)
}

async fn rows(store: &MetricsStore, resolution: i64) -> Vec<Point> {
	sqlx::query_as(point_select!("WHERE resolution = ? ORDER BY instance_id, at"))
		.bind(resolution)
		.fetch_all(&store.pool)
		.await
		.expect("rows")
}

#[tokio::test]
async fn finished_periods_roll_up_weighted_by_samples() {
	let (store, _dir) = store().await;
	let start = NOW - HOUR;
	store
		.record(&[
			(1, bucket(start, 30, 10.0, Some(20.0))),
			(1, bucket(start + MINUTE, 10, 50.0, None)),
			(2, bucket(start, 30, 5.0, None)),
			(1, bucket(start + 10 * MINUTE, 30, 70.0, None)),
		])
		.await
		.expect("record");
	store.maintain(start + 11 * MINUTE).await.expect("maintain");
	assert!(rows(&store, 600).await.is_empty(), "a period is rolled up only after the lag");

	store.maintain(start + 12 * MINUTE).await.expect("maintain");
	let rolled = rows(&store, 600).await;
	assert_eq!(rolled.len(), 2);
	assert_eq!((rolled[0].at, rolled[0].span), (start, 600));
	assert_eq!(rolled[0].cpu_avg, 20.0);
	assert_eq!(rolled[0].cpu_max, 50.0);
	assert_eq!(rolled[0].memory_avg, 25000);
	assert_eq!(rolled[0].tps_avg, Some(20.0));
	assert_eq!(rolled[1].cpu_avg, 5.0);
	assert_eq!(rolled[1].tps_avg, None);

	store.maintain(start + 22 * MINUTE).await.expect("maintain");
	assert_eq!(rows(&store, 600).await.len(), 3);
}

#[tokio::test]
async fn old_buckets_are_dropped_after_their_retention() {
	let (store, _dir) = store().await;
	store.record(&[(1, bucket(NOW - 3 * DAY, 30, 10.0, None)), (1, bucket(NOW - HOUR, 30, 10.0, None))]).await.expect("record");
	store.maintain(NOW).await.expect("maintain");
	let minutes = rows(&store, MINUTE).await;
	assert_eq!(minutes.iter().map(|point| point.at).collect::<Vec<_>>(), vec![NOW - HOUR]);
	assert_eq!(rows(&store, 600).await.len(), 2, "the old minute was rolled up before it was dropped");
	assert_eq!(rows(&store, 3600).await.len(), 1, "the current hour is still open");
}

#[tokio::test]
async fn history_uses_minutes_for_short_ranges() {
	let (store, _dir) = store().await;
	store.record(&[(1, bucket(NOW - 5 * MINUTE, 30, 10.0, None)), (2, bucket(NOW - 5 * MINUTE, 30, 10.0, None))]).await.expect("record");
	let history = store.history(1, NOW - HOUR, NOW, NOW).await.expect("history");
	assert_eq!(history.resolution, MINUTE);
	assert_eq!(history.points.len(), 1);
	assert_eq!(history.points[0].span, MINUTE);
}

#[tokio::test]
async fn coarse_history_ends_with_minutes_not_rolled_up_yet() {
	let (store, _dir) = store().await;
	let start = NOW - DAY;
	let mut buckets: Vec<(InstanceId, Bucket)> = (0..20).map(|minute| (1, bucket(start + minute * MINUTE, 30, 10.0, None))).collect();
	buckets.push((1, bucket(NOW - 3 * MINUTE, 30, 40.0, None)));
	store.record(&buckets).await.expect("record");
	store.maintain(NOW).await.expect("maintain");
	let history = store.history(1, NOW - 7 * DAY, NOW, NOW).await.expect("history");
	assert_eq!(history.resolution, 600);
	let spans: Vec<(i64, i64)> = history.points.iter().map(|point| (point.at, point.span)).collect();
	assert_eq!(spans, vec![(start, 600), (start + 600, 600), (NOW - 3 * MINUTE, MINUTE)]);
}

#[tokio::test]
async fn forget_removes_one_server() {
	let (store, _dir) = store().await;
	store.record(&[(1, bucket(NOW, 30, 10.0, None)), (2, bucket(NOW, 30, 10.0, None))]).await.expect("record");
	store.forget(1).await.expect("forget");
	assert!(store.history(1, NOW - HOUR, NOW + HOUR, NOW).await.expect("history").points.is_empty());
	assert_eq!(store.history(2, NOW - HOUR, NOW + HOUR, NOW).await.expect("history").points.len(), 1);
}

#[tokio::test]
async fn an_unreadable_file_is_set_aside() {
	let dir = tempfile::tempdir().expect("tempdir");
	let file = dir.path().join("metrics.db");
	std::fs::write(&file, vec![0x5a; 8192]).expect("write");
	let store = MetricsStore::open(&file).await.expect("open");
	store.record(&[(1, bucket(NOW, 30, 10.0, None))]).await.expect("record");
	let names: Vec<String> =
		std::fs::read_dir(dir.path()).expect("dir").map(|entry| entry.expect("entry").file_name().to_string_lossy().into_owned()).collect();
	assert!(names.iter().any(|name| name.starts_with("metrics.db.broken-")), "{names:?}");
}

#[tokio::test]
async fn a_file_that_cannot_be_used_falls_back_to_memory() {
	let dir = tempfile::tempdir().expect("tempdir");
	let file = dir.path().join("missing").join("metrics.db");
	let store = MetricsStore::open(&file).await.expect("open");
	store.record(&[(1, bucket(NOW, 30, 10.0, None))]).await.expect("record");
	assert_eq!(store.history(1, NOW - HOUR, NOW + HOUR, NOW).await.expect("history").points.len(), 1);
	assert!(!file.exists());
}
