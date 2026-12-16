use async_trait::async_trait;
use obsidian_common::{InstanceId, Result};
use obsidian_instances::PreStartHook;

use crate::state::AppState;

pub struct ResourcePackStart {
	state: AppState,
}

impl ResourcePackStart {
	pub fn new(state: AppState) -> Self {
		Self { state }
	}
}

#[async_trait]
impl PreStartHook for ResourcePackStart {
	async fn before_start(&self, id: InstanceId) -> Result<()> {
		let configured = self.state.public_url.get();
		self.state.content.refresh_resource_packs_for_start(id, configured.as_deref()).await
	}
}
