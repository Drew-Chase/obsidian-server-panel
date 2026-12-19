//! Account lifecycle: the registry holds the desired state, and [`Host::apply`] makes the
//! container match it. Every operation can be repeated after a failure to finish the job.

use obsidian_hosting_api::{AccountSlug, AccountSpec, AdminSpec, container_name, env};
use serde::Serialize;
use utoipa::ToSchema;

use crate::host::{AccountView, Host, HostError, HostResult};
use crate::registry::{self, Account, AccountState, NewAccount, RegistryError};
use crate::runtime::{ContainerSpec, EnvInputs, account_env, volume_name};

const MIB: i64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recreate {
	/// Leave an existing container as it is, even when it is out of date.
	Never,
	/// Replace a container built from a different spec.
	IfChanged,
}

/// The result of a change that may have restarted the account's panel.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AccountChange {
	pub account: AccountView,
	/// The running container was replaced, which stopped every server in the account.
	pub restarted: bool,
}

impl Host {
	fn container_spec(&self, account: &Account, ports: &[obsidian_hosting_api::PublishedPort], admin: Option<&AdminSpec>) -> HostResult<ContainerSpec> {
		let config = &self.settings.config;
		let limits = self.tier(&account.tier)?.limits;
		let public_url = self.settings.panel_url(&account.slug);
		let agent_url = self.agent_url();
		let (env, secret_env) = account_env(&EnvInputs {
			domain: &self.settings.domain,
			account: &account.slug,
			agent_url: &agent_url,
			token: "",
			ports,
			limits: &limits,
			public_url: &public_url,
			gateway: self.network.gateway,
			admin,
			stop_grace_secs: config.docker.stop_timeout_secs,
			extra: &config.docker.env,
		});
		Ok(ContainerSpec {
			name: container_name(&account.slug),
			image: config.docker.image.clone(),
			volume: volume_name(account.id),
			network: config.docker.network.clone(),
			ip: account.container_ip,
			memory_bytes: i64::from(limits.container_memory_mb()) * MIB,
			nano_cpus: limits.nano_cpus(),
			pids_limit: config.docker.pids_limit,
			stop_timeout_secs: config.docker.stop_timeout_secs,
			publish_ip: config.docker.publish_ip.clone(),
			ports: ContainerSpec::port_mappings(ports),
			env,
			secret_env,
			labels: [(crate::runtime::LABEL_ACCOUNT.to_owned(), account.slug.to_string()), (crate::runtime::LABEL_ACCOUNT_ID.to_owned(), account.id.to_string())].into(),
		})
	}

	/// Makes the account's container match the registry. Returns whether a running container was replaced.
	async fn apply(&self, account: &Account, admin: Option<&AdminSpec>, recreate: Recreate) -> HostResult<bool> {
		let ports = self.registry.ports(account.id).await?;
		let mut spec = self.container_spec(account, &ports, admin)?;
		let timeout = spec.stop_timeout_secs;
		let status = self.runtime.inspect(&spec.name).await?;
		if account.state == AccountState::Suspended {
			if status.is_some() {
				self.runtime.stop(&spec.name, timeout).await?;
			}
			return Ok(false);
		}
		let Some(status) = status else {
			self.create_container(account, &mut spec).await?;
			return Ok(false);
		};
		let current = status.fingerprint.as_deref() == Some(spec.fingerprint().as_str());
		if !current && recreate == Recreate::IfChanged {
			self.runtime.stop(&spec.name, timeout).await?;
			self.runtime.remove(&spec.name).await?;
			self.create_container(account, &mut spec).await?;
			return Ok(status.running);
		}
		if !current {
			tracing::info!(account = %account.slug, "the account's container is out of date; it is rebuilt at its next tier change, rename or resume");
		}
		if !status.running {
			self.runtime.start(&spec.name).await?;
		}
		Ok(false)
	}

	async fn create_container(&self, account: &Account, spec: &mut ContainerSpec) -> HostResult<()> {
		let token = self.registry.issue_token(account.id, registry::now()).await?;
		spec.secret_env.insert(env::HOST_AGENT_TOKEN.to_owned(), token);
		self.runtime.create(spec).await?;
		self.runtime.start(&spec.name).await?;
		tracing::info!(account = %account.slug, container = spec.name, "created the account's container");
		Ok(())
	}

	/// Creates the account, or finishes creating it when the same request is repeated. Returns
	/// `false` when it already existed.
	pub async fn create_account(&self, spec: &AccountSpec) -> HostResult<(AccountView, bool)> {
		let slug = AccountSlug::parse_new(spec.slug.as_str()).map_err(|error| HostError::Invalid(format!("account name: {error}")))?;
		let tier = self.tier(&spec.tier)?.clone();
		check_admin(&spec.admin)?;
		let _creating = self.lock(format!("slug:{slug}")).await;
		match self.registry.account(slug.as_str()).await {
			Ok(existing) => {
				if existing.tier != spec.tier {
					return Err(HostError::Conflict(format!("the account exists on tier \"{}\"; change it through its tier", existing.tier)));
				}
				let _account = self.lock(format!("id:{}", existing.id)).await;
				let existing = self.registry.account_by_id(existing.id).await?;
				self.apply(&existing, Some(&spec.admin), Recreate::Never).await?;
				self.publish().await?;
				return Ok((self.view(&existing).await?, false));
			}
			Err(RegistryError::NotFound(_)) => {}
			Err(error) => return Err(error.into()),
		}
		if let Some(dns) = &self.dns {
			dns.ensure_room(crate::net::host_addresses(&self.settings.config)).await?;
		}
		let new = NewAccount {
			slug: &slug,
			tier: &tier.id,
			extra_ports: tier.limits.published_ports,
			pool: self.settings.config.docker.port_pool,
			subnet: self.network.subnet,
			gateway: self.network.gateway,
		};
		let account = self.registry.create_account(&new, registry::now()).await?;
		let _account = self.lock(format!("id:{}", account.id)).await;
		let applied = self.apply(&account, Some(&spec.admin), Recreate::IfChanged).await;
		self.publish().await?;
		applied?;
		tracing::info!(account = %slug, tier = tier.id, "account created");
		Ok((self.view(&account).await?, true))
	}

	/// Locks the account and reads it again, so the change works on the latest state.
	async fn locked(&self, slug: &str) -> HostResult<(Account, tokio::sync::OwnedMutexGuard<()>)> {
		let id = self.registry.account(slug).await?.id;
		let guard = self.lock(format!("id:{id}")).await;
		Ok((self.registry.account_by_id(id).await?, guard))
	}

	pub async fn change_tier(&self, slug: &str, tier: &str) -> HostResult<AccountChange> {
		let tier = self.tier(tier)?.clone();
		let (account, _guard) = self.locked(slug).await?;
		let account = self.registry.set_tier(account.id, &tier.id, tier.limits.published_ports, self.settings.config.docker.port_pool, registry::now()).await?;
		let restarted = self.apply(&account, None, Recreate::IfChanged).await?;
		self.publish().await?;
		Ok(AccountChange { account: self.view(&account).await?, restarted })
	}

	pub async fn suspend(&self, slug: &str) -> HostResult<AccountView> {
		self.set_state(slug, AccountState::Suspended).await
	}

	pub async fn resume(&self, slug: &str) -> HostResult<AccountView> {
		self.set_state(slug, AccountState::Active).await
	}

	async fn set_state(&self, slug: &str, state: AccountState) -> HostResult<AccountView> {
		let (account, _guard) = self.locked(slug).await?;
		let account = self.registry.set_state(account.id, state, registry::now()).await?;
		let applied = self.apply(&account, None, Recreate::IfChanged).await;
		self.publish().await?;
		applied?;
		self.view(&account).await
	}

	/// Moves the account to a new name. Its container is recreated under the new name with the
	/// same volume, and the old name is held for seven days.
	pub async fn rename(&self, slug: &str, to: &str) -> HostResult<AccountChange> {
		let to = AccountSlug::parse_new(to).map_err(|error| HostError::Invalid(format!("account name: {error}")))?;
		let _target = self.lock(format!("slug:{to}")).await;
		let account = match self.registry.account(slug).await {
			Ok(account) => account,
			Err(RegistryError::NotFound(name)) => return self.finish_rename(slug, &to, name).await,
			Err(error) => return Err(error.into()),
		};
		let (account, _guard) = self.locked(account.slug.as_str()).await?;
		if account.slug == to {
			return Ok(AccountChange { account: self.view(&account).await?, restarted: false });
		}
		self.registry.check_available(&to, Some(account.id), registry::now()).await?;
		let old_container = container_name(&account.slug);
		let was_running = self.runtime.inspect(&old_container).await?.is_some_and(|status| status.running);
		self.runtime.stop(&old_container, self.settings.config.docker.stop_timeout_secs).await?;
		self.runtime.remove(&old_container).await?;
		let renamed = self.registry.rename(account.id, &to, registry::now()).await?;
		let applied = self.apply(&renamed, None, Recreate::IfChanged).await;
		self.publish().await?;
		applied?;
		tracing::info!(from = %account.slug, to = %to, "account renamed");
		Ok(AccountChange { account: self.view(&renamed).await?, restarted: was_running && renamed.state == AccountState::Active })
	}

	/// A repeated rename whose first attempt moved the name but failed before the new container ran.
	async fn finish_rename(&self, from: &str, to: &AccountSlug, missing: String) -> HostResult<AccountChange> {
		let renamed = match self.registry.account(to.as_str()).await {
			Ok(renamed) => renamed,
			Err(RegistryError::NotFound(_)) => return Err(RegistryError::NotFound(missing).into()),
			Err(error) => return Err(error.into()),
		};
		let owner = self.registry.hold(from, registry::now()).await?.and_then(|(owner, _)| owner);
		if owner != Some(renamed.id) {
			return Err(RegistryError::NotFound(missing).into());
		}
		let (renamed, _guard) = self.locked(to.as_str()).await?;
		let applied = self.apply(&renamed, None, Recreate::IfChanged).await;
		self.publish().await?;
		applied?;
		Ok(AccountChange { account: self.view(&renamed).await?, restarted: false })
	}

	/// Removes the container, the volume when asked, and the account. Repeating it while the name
	/// is held after a deletion succeeds, and removes a volume the first deletion kept when asked.
	pub async fn delete(&self, slug: &str, remove_volume: bool) -> HostResult<()> {
		let account = match self.registry.account(slug).await {
			Ok(account) => account,
			Err(RegistryError::NotFound(name)) => return self.delete_again(slug, remove_volume, name).await,
			Err(error) => return Err(error.into()),
		};
		let (account, _guard) = self.locked(account.slug.as_str()).await?;
		let container = container_name(&account.slug);
		self.runtime.stop(&container, self.settings.config.docker.stop_timeout_secs).await?;
		self.runtime.remove(&container).await?;
		let volume = volume_name(account.id);
		if remove_volume {
			self.runtime.remove_volume(&volume).await?;
		}
		self.registry.delete_account(account.id, (!remove_volume).then_some(volume.as_str()), registry::now()).await?;
		self.publish().await?;
		tracing::info!(account = %account.slug, remove_volume, "account deleted");
		Ok(())
	}

	async fn delete_again(&self, slug: &str, remove_volume: bool, missing: String) -> HostResult<()> {
		let _name = self.lock(format!("slug:{slug}")).await;
		let now = registry::now();
		if !matches!(self.registry.hold(slug, now).await?, Some((None, _))) {
			return Err(RegistryError::NotFound(missing).into());
		}
		if remove_volume && let Some(volume) = self.registry.held_volume(slug, now).await? {
			self.runtime.remove_volume(&volume).await?;
			self.registry.forget_held_volume(slug).await?;
			tracing::info!(account = slug, volume, "removed the deleted account's volume");
		}
		Ok(())
	}

	/// At start-up: start every active account's container, create missing ones, and stop suspended
	/// ones. Out-of-date containers are left running, so restarting the agent never restarts servers.
	pub async fn reconcile_all(&self) -> HostResult<()> {
		for account in self.registry.accounts().await? {
			let _guard = self.lock(format!("id:{}", account.id)).await;
			if let Err(error) = self.apply(&account, None, Recreate::Never).await {
				tracing::error!(account = %account.slug, %error, "could not bring the account's container up to date");
			}
		}
		self.publish().await
	}
}

fn check_admin(admin: &AdminSpec) -> HostResult<()> {
	if admin.username.trim().is_empty() || admin.password.is_empty() || !admin.email.contains('@') {
		return Err(HostError::Invalid("the admin needs a username, an email address and a password".to_owned()));
	}
	Ok(())
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
