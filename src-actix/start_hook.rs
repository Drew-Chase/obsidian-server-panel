use async_trait::async_trait;
use obsidian_common::{InstanceId, Result};
use obsidian_content::StagedReport;
use obsidian_instances::PreStartHook;

use crate::state::AppState;

const KIND: &str = "content.staged";

pub struct StartHook {
	state: AppState,
}

impl StartHook {
	pub fn new(state: AppState) -> Self {
		Self { state }
	}

	async fn notify_failures(&self, id: InstanceId, report: &StagedReport) {
		if report.failed.is_empty() {
			return;
		}
		let Ok(instance) = self.state.instances.get(id).await else {
			return;
		};
		let title = format!("Some staged updates for {} were not applied", instance.name);
		let body = report
			.failed
			.iter()
			.map(|failure| format!("{}: {}", failure.filename, failure.error))
			.collect::<Vec<_>>()
			.join("\n");
		if let Err(error) = self.state.auth.notify(instance.owner_id, KIND, &title, &body).await {
			tracing::warn!(%error, instance = id, "could not notify the owner about staged updates");
		}
	}
}

#[async_trait]
impl PreStartHook for StartHook {
	async fn before_start(&self, id: InstanceId) -> Result<()> {
		let staged = self.state.content.apply_staged(id).await;
		if let Ok(report) = &staged {
			self.notify_failures(id, report).await;
		}
		let configured = self.state.public_url.get();
		self.state.content.refresh_resource_packs_for_start(id, configured.as_deref()).await?;
		staged.map(drop)
	}
}
