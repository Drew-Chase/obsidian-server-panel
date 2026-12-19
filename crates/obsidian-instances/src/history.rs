use std::time::Duration;

use chrono::Utc;
use obsidian_common::{InstanceId, Result};
use obsidian_metrics::{Bucket, History, MetricsStore};
use tokio::sync::mpsc;

use crate::manager::InstanceManager;

const MAINTAIN_EVERY: Duration = Duration::from_secs(60 * 60);

pub(crate) type Finished = Vec<(InstanceId, Bucket)>;

/// Writes finished minutes off the sampling loop, and rolls the history up after each batch and hourly while idle.
pub(crate) fn spawn_writer(store: MetricsStore) -> mpsc::UnboundedSender<Finished> {
	let (sender, mut receiver) = mpsc::unbounded_channel::<Finished>();
	tokio::spawn(async move {
		let mut maintenance = tokio::time::interval(MAINTAIN_EVERY);
		loop {
			tokio::select! {
				batch = receiver.recv() => {
					let Some(batch) = batch else { return };
					if let Err(error) = store.record(&batch).await {
						tracing::warn!(%error, "could not record performance history");
					}
				}
				_ = maintenance.tick() => {}
			}
			if let Err(error) = store.maintain(Utc::now().timestamp()).await {
				tracing::warn!(%error, "could not roll up performance history");
			}
		}
	});
	sender
}

impl InstanceManager {
	/// CPU, memory, players and tick rate between `from` and `to`, in Unix seconds.
	pub async fn history(&self, id: InstanceId, from: i64, to: i64) -> Result<History> {
		self.metrics.history(id, from, to, Utc::now().timestamp()).await
	}

	pub(crate) fn remember_sample(&self, id: InstanceId, now: i64, resources: Option<(f32, u64)>, players: Option<u32>) {
		let mut live = self.live();
		let Some(live) = live.get_mut(&id) else { return };
		if let Some((cpu, memory)) = resources {
			live.history.resources(now, cpu, memory);
		}
		if let Some(online) = players {
			live.history.players(now, online);
		}
	}

	pub(crate) fn finished_history(&self, now: i64) -> Finished {
		self.live()
			.iter_mut()
			.flat_map(|(id, live)| {
				let id = *id;
				live.history.take_finished(now).into_iter().map(move |bucket| (id, bucket))
			})
			.collect()
	}
}
