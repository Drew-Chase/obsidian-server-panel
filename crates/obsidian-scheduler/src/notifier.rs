use async_trait::async_trait;
use obsidian_common::UserId;

#[async_trait]
pub trait FailureNotifier: Send + Sync {
	async fn run_failed(&self, user: UserId, title: &str, body: &str);
}
