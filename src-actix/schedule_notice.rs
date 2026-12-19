use std::sync::Arc;

use async_trait::async_trait;
use obsidian_auth::AuthService;
use obsidian_common::UserId;
use obsidian_scheduler::FailureNotifier;

const KIND: &str = "schedule.failed";

pub struct ScheduleNotice {
	auth: Arc<AuthService>,
}

impl ScheduleNotice {
	pub fn new(auth: Arc<AuthService>) -> Self {
		Self { auth }
	}
}

#[async_trait]
impl FailureNotifier for ScheduleNotice {
	async fn run_failed(&self, user: UserId, title: &str, body: &str) {
		if let Err(error) = self.auth.notify(user, KIND, title, body).await {
			tracing::warn!(%error, user, "could not notify the owner about a failed schedule");
		}
	}
}
