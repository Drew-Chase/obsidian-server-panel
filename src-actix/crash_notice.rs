use std::sync::Arc;

use async_trait::async_trait;
use obsidian_auth::AuthService;
use obsidian_instances::{CrashHook, CrashOutcome, Instance};

const KIND: &str = "instance.crash";

pub struct CrashNotice {
	auth: Arc<AuthService>,
}

impl CrashNotice {
	pub fn new(auth: Arc<AuthService>) -> Self {
		Self { auth }
	}
}

#[async_trait]
impl CrashHook for CrashNotice {
	async fn crashed(&self, instance: &Instance, outcome: CrashOutcome) {
		let (title, body) = match outcome {
			CrashOutcome::Restarting { attempt, limit } => (
				format!("{} crashed", instance.name),
				format!("It is being restarted (attempt {attempt} of {limit}). Check the console for the cause."),
			),
			CrashOutcome::GaveUp { crashes } => (
				format!("{} keeps crashing", instance.name),
				format!("It crashed {crashes} times in a short while and was left stopped. Check the console for the cause."),
			),
		};
		if let Err(error) = self.auth.notify(instance.owner_id, KIND, &title, &body).await {
			tracing::warn!(%error, instance = instance.id, "could not notify the owner about a crash");
		}
	}
}
