use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};

use obsidian_hosting_api::{AccountInfo, RouteSet, RouteState, RouteStatus, RouteStatusReport, Tier};
use obsidian_router::{RouteTable, Routes};
use serde::Serialize;
use tokio::sync::{Mutex, OwnedMutexGuard};
use utoipa::ToSchema;

use crate::config::Settings;
use crate::dns::{DnsError, DnsSync, SyncReport};
use crate::registry::{Account, AccountState, Registry, RegistryError};
use crate::runtime::{ContainerRuntime, NetworkInfo, RuntimeError};
use crate::tiers::Tiers;

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum HostError {
	#[error(transparent)]
	Registry(#[from] RegistryError),
	#[error(transparent)]
	Runtime(#[from] RuntimeError),
	#[error(transparent)]
	Dns(#[from] DnsError),
	#[error("{0}")]
	Invalid(String),
	#[error("there is no tier \"{0}\"")]
	UnknownTier(String),
	#[error("{0}")]
	Conflict(String),
}

pub type HostResult<T> = Result<T, HostError>;

/// Everything the APIs and background tasks share.
pub struct Host {
	pub settings: Settings,
	pub tiers: Tiers,
	pub registry: Registry,
	pub runtime: Arc<dyn ContainerRuntime>,
	pub dns: Option<Arc<DnsSync>>,
	pub network: NetworkInfo,
	pub routes: Routes,
	/// Held from reading the registry until the table is stored, so a slower rebuild never replaces a newer one.
	refresh: Mutex<()>,
	locks: StdMutex<HashMap<String, Arc<Mutex<()>>>>,
}

/// An account as billing sees it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AccountView {
	#[schema(value_type = String)]
	pub slug: obsidian_hosting_api::AccountSlug,
	pub tier: String,
	pub state: AccountState,
	pub limits: obsidian_hosting_api::AccountLimits,
	pub panel_url: String,
	pub container: String,
	pub published_ports: Vec<obsidian_hosting_api::PublishedPort>,
	pub disk_used_bytes: Option<u64>,
	/// Unix seconds of the last disk measurement.
	pub disk_checked_at: Option<i64>,
	/// The volume holds more than the tier's disk. The panel blocks writes; billing may want to act too.
	pub over_quota: bool,
	pub created_at: i64,
}

impl Host {
	pub fn new(settings: Settings, tiers: Tiers, registry: Registry, runtime: Arc<dyn ContainerRuntime>, dns: Option<Arc<DnsSync>>, network: NetworkInfo) -> Self {
		Self { settings, tiers, registry, runtime, dns, network, routes: Routes::default(), refresh: Mutex::new(()), locks: StdMutex::new(HashMap::new()) }
	}

	/// Serialises changes to one account. Keys are `id:{id}` for accounts and `slug:{slug}` for names being created.
	pub async fn lock(&self, key: String) -> OwnedMutexGuard<()> {
		let lock = {
			let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
			locks.retain(|_, lock| Arc::strong_count(lock) > 1);
			Arc::clone(locks.entry(key).or_default())
		};
		lock.lock_owned().await
	}

	pub fn tier(&self, id: &str) -> HostResult<&Tier> {
		self.tiers.get(id).ok_or_else(|| HostError::UnknownTier(id.to_owned()))
	}

	pub fn agent_url(&self) -> String {
		format!("http://{}:{}", self.network.gateway, self.settings.config.listen.panel_port)
	}

	/// Rebuilds the routers' table from the registry: every active account's panel host and server routes.
	pub async fn refresh_routes(&self) -> HostResult<()> {
		let _refresh = self.refresh.lock().await;
		let mut builder = RouteTable::builder();
		for (account, routes) in self.registry.accounts_with_routes().await? {
			if account.state == AccountState::Active {
				builder.account(&self.settings.domain, &account.slug, IpAddr::V4(account.container_ip), &routes);
			}
		}
		let table = builder.build();
		tracing::debug!(panels = table.panel_hosts(), servers = table.java_hosts(), "routing table replaced");
		self.routes.store(table);
		Ok(())
	}

	/// Brings DNS in line with the registry. Without a DNS provider this does nothing.
	pub async fn sync_dns(&self) -> HostResult<Option<SyncReport>> {
		let Some(dns) = &self.dns else {
			return Ok(None);
		};
		let active: Vec<_> = self.registry.accounts().await?.into_iter().filter(|account| account.state == AccountState::Active).map(|account| account.slug).collect();
		let addresses = crate::net::host_addresses(&self.settings.config);
		Ok(Some(dns.reconcile(&active, addresses).await?))
	}

	/// DNS and routes after a change. DNS failures are logged, because the drift pass repairs them.
	pub async fn publish(&self) -> HostResult<()> {
		if let Err(error) = self.sync_dns().await {
			tracing::warn!(%error, "DNS could not be updated now; the next drift pass retries");
		}
		self.refresh_routes().await
	}

	pub async fn view(&self, account: &Account) -> HostResult<AccountView> {
		let limits = self.tier(&account.tier)?.limits;
		let quota = u64::from(limits.disk_gb) * GIB;
		Ok(AccountView {
			slug: account.slug.clone(),
			tier: account.tier.clone(),
			state: account.state,
			limits,
			panel_url: self.settings.panel_url(&account.slug),
			container: obsidian_hosting_api::container_name(&account.slug),
			published_ports: self.registry.ports(account.id).await?,
			disk_used_bytes: account.disk_used_bytes,
			disk_checked_at: account.disk_checked_at,
			over_quota: account.disk_used_bytes.is_some_and(|used| used > quota),
			created_at: account.created_at,
		})
	}

	pub async fn account_info(&self, account: &Account) -> HostResult<AccountInfo> {
		Ok(AccountInfo {
			account: account.slug.clone(),
			domain: self.settings.domain.clone(),
			tier: account.tier.clone(),
			limits: self.tier(&account.tier)?.limits,
			published_ports: self.registry.ports(account.id).await?,
		})
	}

	/// Stores a panel's full route set and reports what the routers now do with each route.
	pub async fn push_routes(&self, account: &Account, routes: &RouteSet) -> HostResult<RouteStatusReport> {
		routes.validate().map_err(|error| HostError::Invalid(error.to_string()))?;
		self.registry.store_routes(account.id, routes, crate::registry::now()).await?;
		self.refresh_routes().await?;
		Ok(route_status(account, routes))
	}

	pub async fn route_report(&self, account: &Account) -> HostResult<RouteStatusReport> {
		Ok(route_status(account, &self.registry.routes(account.id).await?))
	}
}

pub fn route_status(account: &Account, routes: &RouteSet) -> RouteStatusReport {
	let suspended = account.state == AccountState::Suspended;
	RouteStatusReport {
		routes: routes
			.routes
			.iter()
			.map(|route| {
				let (state, reason) = match (suspended, route.sleeping) {
					(true, _) => (RouteState::NotRouted, Some("the account is suspended".to_owned())),
					(false, true) => (RouteState::Asleep, None),
					(false, false) => (RouteState::Routed, None),
				};
				RouteStatus { slug: route.slug.clone(), state, reason }
			})
			.collect(),
	}
}
