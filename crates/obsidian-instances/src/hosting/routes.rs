//! Keeps the agent's routing table in step with the servers. Every push sends the whole table, so a missed push is
//! repaired by the next one, and a timer pushes again every 5 minutes.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use obsidian_common::{CommonError, InstanceId, Loader, Result};
use obsidian_hosting_api::{MAX_ALIASES, Route, RouteSet, RouteState, RouteStatusReport, ServerSlug};
use tokio::sync::Notify;
use tokio::task::JoinHandle;

use super::AgentClient;
use crate::manager::InstanceManager;

const REPAIR_EVERY: Duration = Duration::from_secs(5 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// Changes often come in bursts, such as a create followed by its first start, so they share one push.
const SETTLE: Duration = Duration::from_millis(500);

#[derive(Clone, Default)]
pub(crate) struct RouteSync {
	wake: Arc<Notify>,
	report: Arc<RwLock<Option<RouteStatusReport>>>,
}

type RouteRow = (InstanceId, Option<String>, i64, String, String);

impl InstanceManager {
	/// Asks the sync task for a push soon. A no-op outside hosted mode.
	pub(crate) fn request_route_sync(&self) {
		if self.hosting().is_some_and(|hosting| hosting.agent.is_some()) {
			self.route_sync.wake.notify_one();
		}
	}

	/// The routing table for this account: every Java server and proxy, except servers linked behind a proxy, which
	/// listen on loopback only. Bedrock servers have no host name to route by.
	pub async fn route_set(&self) -> Result<RouteSet> {
		let rows: Vec<RouteRow> = sqlx::query_as(
			"SELECT id, slug, port, loader, mc_version FROM instances \
			 WHERE id NOT IN (SELECT server_id FROM proxy_links) ORDER BY id",
		)
		.fetch_all(self.db.pool())
		.await?;
		let mut aliases = self.live_aliases().await?;
		let mut routes = Vec::with_capacity(rows.len());
		for (id, slug, port, loader, mc_version) in rows {
			let Ok(loader) = Loader::from_str(&loader) else { continue };
			let (Some(slug), Ok(internal_port)) = (slug.and_then(|slug| ServerSlug::parse(&slug).ok()), u16::try_from(port)) else {
				continue;
			};
			if loader.is_bedrock() || internal_port == 0 {
				continue;
			}
			routes.push(Route {
				slug,
				aliases: aliases.remove(&id).unwrap_or_default(),
				internal_port,
				proxy_protocol: self.route_proxy_protocol(id, loader, &mc_version),
				sleeping: self.is_sleeping(id),
			});
		}
		let set = RouteSet { routes };
		set.validate().map_err(|error| CommonError::Other(format!("the routing table is invalid: {error}")))?;
		Ok(set)
	}

	/// Old slugs still in their 7 days, newest first and at most [`MAX_ALIASES`] per server.
	async fn live_aliases(&self) -> Result<HashMap<InstanceId, Vec<ServerSlug>>> {
		let rows: Vec<(InstanceId, String)> = sqlx::query_as(
			"SELECT instance_id, slug FROM instance_slug_aliases WHERE expires_at > unixepoch() ORDER BY expires_at DESC, slug",
		)
		.fetch_all(self.db.pool())
		.await?;
		let mut aliases: HashMap<InstanceId, Vec<ServerSlug>> = HashMap::new();
		for (id, slug) in rows {
			let Ok(slug) = ServerSlug::parse(&slug) else { continue };
			let list = aliases.entry(id).or_default();
			if list.len() < MAX_ALIASES {
				list.push(slug);
			}
		}
		Ok(aliases)
	}

	/// Pushes the routing table now and keeps the agent's answer.
	pub async fn sync_routes(&self) -> Result<RouteStatusReport> {
		let agent = self.hosting().and_then(|hosting| hosting.agent.clone()).ok_or_else(|| {
			CommonError::Conflict("this panel has no host agent to send routes to".into())
		})?;
		self.push_routes(&agent).await
	}

	async fn push_routes(&self, agent: &AgentClient) -> Result<RouteStatusReport> {
		let report = agent.push_routes(&self.route_set().await?).await?;
		*self.route_sync.report.write().unwrap_or_else(PoisonError::into_inner) = Some(report.clone());
		Ok(report)
	}

	/// Pushes routes whenever a server changes how it is reached, and every 5 minutes. `None` outside hosted mode.
	pub fn spawn_route_sync(&self) -> Option<JoinHandle<()>> {
		let agent = self.hosting()?.agent.clone()?;
		let manager = self.clone();
		Some(tokio::spawn(async move {
			loop {
				let wait = match manager.push_routes(&agent).await {
					Ok(_) => REPAIR_EVERY,
					Err(error) => {
						tracing::warn!(%error, "could not send the routing table to the host agent");
						RETRY_AFTER
					}
				};
				let _ = tokio::time::timeout(wait, manager.route_sync.wake.notified()).await;
				tokio::time::sleep(SETTLE).await;
			}
		}))
	}

	/// How the agent routes `slug`, from its last answer. `None` outside hosted mode or before the first answer.
	pub fn route_state(&self, slug: &str) -> Option<RouteState> {
		if !self.is_hosted() {
			return None;
		}
		let report = self.route_sync.report.read().unwrap_or_else(PoisonError::into_inner);
		report.as_ref().map(|report| report.state_of(slug))
	}
}
