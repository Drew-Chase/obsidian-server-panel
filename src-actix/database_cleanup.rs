use std::sync::Arc;

use async_trait::async_trait;
use obsidian_auth::AuthService;
use obsidian_databases::DatabaseManager;
use obsidian_instances::{DeleteHook, Instance};

const KIND: &str = "databases.orphaned";

/// Drops a deleted server's databases from their hosts. A host that can't be reached never blocks the deletion; the
/// administrators are told what was left behind instead.
pub struct DatabaseCleanup {
	databases: Arc<DatabaseManager>,
	auth: Arc<AuthService>,
}

impl DatabaseCleanup {
	pub fn new(databases: Arc<DatabaseManager>, auth: Arc<AuthService>) -> Self {
		Self { databases, auth }
	}

	async fn report(&self, instance: &Instance, failures: &[String]) {
		let title = format!("Databases of {} were left on their host", instance.name);
		let body = format!("Remove them by hand: {}", failures.join("; "));
		if let Err(error) = self.auth.notify_admins(KIND, &title, &body).await {
			tracing::warn!(%error, instance = instance.id, "could not report leftover databases");
		}
	}
}

#[async_trait]
impl DeleteHook for DatabaseCleanup {
	async fn before_delete(&self, instance: &Instance) {
		let failures = match self.databases.remove_all(instance.id).await {
			Ok(failures) => failures,
			Err(error) => vec![error.to_string()],
		};
		if failures.is_empty() {
			return;
		}
		tracing::warn!(instance = instance.id, failures = ?failures, "databases of a deleted server could not be removed");
		self.report(instance, &failures).await;
	}
}
