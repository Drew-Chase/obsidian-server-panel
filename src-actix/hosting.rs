//! Hosted mode and disk quotas. The host agent describes the account through `OBSIDIAN_HOSTED_*` and friends, which
//! are read here exactly as written, because figment turns an all-digit account name or token into a number.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use color_eyre::Result;
use color_eyre::eyre::eyre;
use obsidian_common::quota::{self, QuotaScope};
use obsidian_hosting_api::{AccountSlug, Domain, PublishedPort, env, parse_port_list};
use obsidian_instances::{AgentClient, Hosting};
use serde::Serialize;
use tokio::sync::Notify;
use utoipa::ToSchema;

use crate::state::AppState;

const MEASURE_EVERY: Duration = Duration::from_secs(2 * 60);
const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct HostedConfig {
	pub domain: Domain,
	pub account: AccountSlug,
	pub agent_url: Option<String>,
	pub agent_token: Option<String>,
	pub published: Vec<PublishedPort>,
}

impl fmt::Debug for HostedConfig {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("HostedConfig")
			.field("domain", &self.domain)
			.field("account", &self.account)
			.field("agent_url", &self.agent_url)
			.field("agent_token", &self.agent_token.as_ref().map(|_| "<redacted>"))
			.field("published", &self.published)
			.finish()
	}
}

fn var(name: &str) -> Option<String> {
	std::env::var(name).ok().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty())
}

impl HostedConfig {
	/// `None` unless both the domain and the account are set. Anything else that is set but invalid stops the panel,
	/// since a hosted panel that guessed would publish wrong addresses.
	pub fn from_env() -> Result<Option<Self>> {
		let (domain, account) = match (var(env::HOSTED_DOMAIN), var(env::HOSTED_ACCOUNT)) {
			(Some(domain), Some(account)) => (domain, account),
			(None, None) => return Ok(None),
			_ => return Err(eyre!("{} and {} must be set together", env::HOSTED_DOMAIN, env::HOSTED_ACCOUNT)),
		};
		let domain = Domain::parse(&domain).map_err(|error| eyre!("{}: {error}", env::HOSTED_DOMAIN))?;
		let account = AccountSlug::parse(&account).map_err(|error| eyre!("{}: {error}", env::HOSTED_ACCOUNT))?;
		let published = match var(env::PUBLISHED_PORTS) {
			Some(list) => parse_port_list(&list).map_err(|error| eyre!("{}: {error}", env::PUBLISHED_PORTS))?,
			None => Vec::new(),
		};
		Ok(Some(Self { domain, account, agent_url: var(env::HOST_AGENT_URL), agent_token: var(env::HOST_AGENT_TOKEN), published }))
	}

	pub fn hosting(&self) -> Hosting {
		let agent = match (&self.agent_url, &self.agent_token) {
			(Some(url), Some(token)) => AgentClient::new(url, token)
				.inspect_err(|error| tracing::error!(%error, "routes are not sent to the host agent"))
				.ok(),
			_ => {
				tracing::warn!("{} or {} is missing, so routes are not sent to the host agent", env::HOST_AGENT_URL, env::HOST_AGENT_TOKEN);
				None
			}
		};
		Hosting { domain: self.domain.clone(), account: self.account.clone(), published: self.published.clone(), agent }
	}
}

/// Measures every disk quota now and every few minutes, or when [`refresh`] asks.
pub fn spawn_quotas(state: AppState) {
	tokio::spawn(async move {
		loop {
			if let Err(error) = measure(&state).await {
				tracing::warn!(%error, "could not measure the disk quotas");
			}
			let _ = tokio::time::timeout(MEASURE_EVERY, quota_wake().notified()).await;
		}
	});
}

fn quota_wake() -> &'static Notify {
	static WAKE: Notify = Notify::const_new();
	&WAKE
}

/// Measures the quotas again soon, after a limit changed or a server was created or deleted.
pub fn refresh() {
	quota_wake().notify_one();
}

async fn measure(state: &AppState) -> obsidian_common::Result<()> {
	let mut planned: Vec<(String, Vec<PathBuf>, u64)> = Vec::new();
	if let Some(gb) = state.config.disk_quota_gb {
		let mut roots = vec![state.paths.data_dir.clone()];
		let backups = state.backups.location();
		if !within(&backups, &state.paths.data_dir) {
			roots.push(backups);
		}
		planned.push(("this panel".into(), roots, u64::from(gb).saturating_mul(GIB)));
	}
	for limit in state.instances.disk_limits().await? {
		let roots = limit.servers.iter().flat_map(|(id, dir)| [dir.clone(), state.backups.instance_dir(*id)]).collect();
		planned.push((limit.label, roots, u64::from(limit.limit_gb).saturating_mul(GIB)));
	}
	if planned.is_empty() {
		quota::replace(Vec::new());
		return Ok(());
	}
	let scopes = tokio::task::spawn_blocking(move || {
		let mut sizes: HashMap<PathBuf, u64> = HashMap::new();
		planned
			.into_iter()
			.map(|(label, roots, limit)| {
				let used = roots.iter().map(|root| *sizes.entry(root.clone()).or_insert_with(|| quota::dir_size(root))).sum();
				QuotaScope { label, roots, limit, used }
			})
			.collect()
	})
	.await
	.map_err(|error| obsidian_common::CommonError::Other(format!("the disk quota measurement stopped: {error}")))?;
	quota::replace(scopes);
	Ok(())
}

fn within(path: &Path, root: &Path) -> bool {
	let absolute = |path: &Path| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
	absolute(path).starts_with(absolute(root))
}

/// What `/health` tells the UI about hosted mode.
#[derive(Debug, Serialize, ToSchema)]
pub struct HostingInfo {
	pub domain: String,
	pub account: String,
	/// `{account}.{domain}`: the panel, SFTP and every published port.
	pub account_host: String,
	/// Settings the hosting provider owns, which the UI shows read-only or hides.
	pub managed: Vec<&'static str>,
	/// Host ports forwarded into this account, for extra ports, Geyser and Bedrock.
	pub published_ports: Vec<PublishedPort>,
}

pub fn info(state: &AppState) -> Option<HostingInfo> {
	let hosting = state.instances.hosting()?;
	let config = &state.config;
	let mut managed = vec!["upnp", "public_url", "backups_dir", "port_ranges", "service_tokens", "suspension", "data_paths"];
	let supplied = [
		(config.smtp.is_some(), "smtp"),
		(config.database_host.is_some(), "database_host"),
		(config.memory_limit_mb.is_some(), "memory_limit"),
		(config.disk_quota_gb.is_some(), "disk_quota"),
	];
	managed.extend(supplied.into_iter().filter_map(|(set, name)| set.then_some(name)));
	Some(HostingInfo {
		domain: hosting.domain.to_string(),
		account: hosting.account.to_string(),
		account_host: hosting.account_host(),
		managed,
		published_ports: hosting.published.clone(),
	})
}
