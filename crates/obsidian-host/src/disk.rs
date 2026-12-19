use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::host::{Host, HostResult};
use crate::registry;
use crate::runtime::volume_name;

const GIB: u64 = 1024 * 1024 * 1024;

/// Measures every account volume and records the size. Returns the accounts over their tier's disk.
pub async fn measure(host: &Host) -> HostResult<Vec<String>> {
	let sizes = host.runtime.volume_sizes().await?;
	let now = registry::now();
	let mut over = Vec::new();
	for account in host.registry.accounts().await? {
		let Some(&bytes) = sizes.get(&volume_name(account.id)) else {
			continue;
		};
		host.registry.set_disk_usage(account.id, bytes, now).await?;
		let quota = host.tier(&account.tier).map(|tier| u64::from(tier.limits.disk_gb) * GIB).unwrap_or(u64::MAX);
		if bytes > quota {
			tracing::warn!(account = %account.slug, used = bytes, quota, "an account volume is over its disk quota");
			over.push(account.slug.to_string());
		}
	}
	Ok(over)
}

/// The panel enforces the quota itself; this keeps billing's view current and flags overshoot.
pub fn spawn(host: Arc<Host>, interval: Duration, shutdown: CancellationToken) {
	tokio::spawn(async move {
		loop {
			if let Err(error) = measure(&host).await {
				tracing::warn!(%error, "could not measure account volumes");
			}
			tokio::select! {
				() = shutdown.cancelled() => return,
				() = tokio::time::sleep(interval) => {}
			}
		}
	});
}
