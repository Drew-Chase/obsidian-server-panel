//! Links a proxy (Velocity, Waterfall, BungeeCord) to game servers on this panel. The links live in the database; the
//! proxy's server list, its forwarding mode and each server's side of the forwarding are written from them whenever the
//! links change and again before every launch, so ports and software changes are picked up.

pub(crate) mod backend;
mod bungee;
pub(crate) mod forwarding;
pub(crate) mod store;
pub(crate) mod velocity;
pub(crate) mod yaml;

use std::collections::{BTreeMap, HashSet};

use obsidian_common::{CommonError, InstanceId, Loader, Result};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub use forwarding::{Forwarding, ForwardingSupport};

use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::ports::BEGIN_WRITE;
use store::LinkRow;

const MAX_NAME_LENGTH: usize = 32;
const DEFAULT_NAME: &str = "server";

#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct LinkRequest {
	pub server_id: InstanceId,
	/// The server's name in the proxy, used by `/server <name>`. Defaults to one made from the instance name.
	#[serde(default)]
	pub name: Option<String>,
	/// Players join a fallback server first, and move to the next one when it goes down.
	#[serde(default = "default_fallback")]
	pub fallback: bool,
}

fn default_fallback() -> bool {
	true
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkedServer {
	pub server_id: InstanceId,
	pub name: String,
	pub fallback: bool,
	pub server_name: String,
	#[schema(value_type = String)]
	pub loader: Loader,
	pub mc_version: String,
	pub port: u16,
	pub support: ForwardingSupport,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ProxyNetwork {
	pub proxy_id: InstanceId,
	/// The strongest forwarding every linked server understands.
	pub forwarding: Forwarding,
	pub servers: Vec<LinkedServer>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct LinkedProxy {
	pub proxy_id: InstanceId,
	pub proxy_name: String,
	pub name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct PlannedServer {
	pub name: String,
	pub port: u16,
	pub fallback: bool,
}

impl PlannedServer {
	fn address(&self) -> String {
		format!("{}:{}", backend::LOOPBACK, self.port)
	}
}

#[derive(Debug, Clone)]
pub(crate) struct ProxyPlan {
	pub port: u16,
	pub forwarding: Forwarding,
	pub servers: Vec<PlannedServer>,
}

impl ProxyPlan {
	/// A proxy with no fallback cannot place a joining player, so the first server stands in when none is marked.
	fn fallbacks(&self) -> impl Iterator<Item = &str> {
		let marked = self.servers.iter().any(|server| server.fallback);
		self.servers
			.iter()
			.enumerate()
			.filter(move |(index, server)| server.fallback || (!marked && *index == 0))
			.map(|(_, server)| server.name.as_str())
	}
}

struct Member {
	link: LinkRow,
	server: Instance,
	support: ForwardingSupport,
}

impl InstanceManager {
	pub async fn proxy_network(&self, proxy_id: InstanceId) -> Result<ProxyNetwork> {
		let proxy = self.get(proxy_id).await?;
		ensure_proxy(&proxy)?;
		let (members, forwarding) = self.members(&proxy).await?;
		Ok(ProxyNetwork { proxy_id, forwarding, servers: members.into_iter().map(linked_server).collect() })
	}

	pub async fn linked_proxy(&self, server_id: InstanceId) -> Result<Option<LinkedProxy>> {
		let Some(link) = store::link_of_server(self.db.pool(), server_id).await? else { return Ok(None) };
		let proxy = self.get(link.proxy_id).await?;
		Ok(Some(LinkedProxy { proxy_id: proxy.id, proxy_name: proxy.name, name: link.name }))
	}

	pub async fn proxy_link_ids(&self, proxy_id: InstanceId) -> Result<Vec<InstanceId>> {
		Ok(store::links(self.db.pool(), proxy_id).await?.into_iter().map(|link| link.server_id).collect())
	}

	/// Replaces the proxy's links and rewrites the config of the proxy and of every server linked or unlinked. Running
	/// servers read it on their next start.
	pub async fn set_proxy_links(&self, proxy_id: InstanceId, requested: Vec<LinkRequest>) -> Result<ProxyNetwork> {
		let proxy = self.get(proxy_id).await?;
		ensure_proxy(&proxy)?;
		let current = store::links(self.db.pool(), proxy_id).await?;
		let mut rows = Vec::with_capacity(requested.len());
		let mut taken: HashSet<String> = HashSet::new();
		let mut seen: HashSet<InstanceId> = HashSet::new();
		for request in &requested {
			if !seen.insert(request.server_id) {
				return Err(CommonError::Invalid(format!("server {} is listed twice", request.server_id)));
			}
			let server = self.get(request.server_id).await?;
			if server.loader.is_proxy() {
				return Err(CommonError::Invalid(format!("{} is a proxy, and a proxy cannot be linked to another", server.name)));
			}
			if server.loader.is_bedrock() {
				return Err(CommonError::Invalid(format!("{} is a Bedrock server, which a Java proxy cannot reach; set up Geyser on the proxy instead", server.name)));
			}
			if let Some(other) = store::link_of_server(self.db.pool(), server.id).await?.filter(|link| link.proxy_id != proxy_id) {
				let owner = self.get(other.proxy_id).await.map(|proxy| proxy.name).unwrap_or_else(|_| other.proxy_id.to_string());
				return Err(CommonError::Conflict(format!("{} is already linked to {owner}", server.name)));
			}
			let name = match request.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
				Some(name) => valid_name(name)?,
				None => unique_name(&slug(&server.name), &taken),
			};
			if !taken.insert(name.clone()) {
				return Err(CommonError::Invalid(format!("two servers are named '{name}'")));
			}
			let previous = match current.iter().find(|link| link.server_id == server.id) {
				Some(existing) => backend::Previous {
					online_mode: existing.previous_online_mode.clone(),
					server_ip: existing.previous_server_ip.clone(),
				},
				None => backend::previous(&server.directory).await?,
			};
			rows.push(LinkRow {
				proxy_id,
				server_id: server.id,
				name,
				fallback: request.fallback,
				previous_online_mode: previous.online_mode,
				previous_server_ip: previous.server_ip,
			});
		}
		let mut tx = self.db.pool().begin_with(BEGIN_WRITE).await?;
		store::replace(&mut tx, proxy_id, &rows).await?;
		tx.commit().await?;
		self.request_route_sync();
		for removed in current.iter().filter(|link| !seen.contains(&link.server_id)) {
			self.release_link(removed).await;
		}
		self.write_proxy_config(&proxy).await?;
		self.proxy_network(proxy_id).await
	}

	/// Puts every linked server back the way it was before the link. Used when the proxy is deleted.
	pub(crate) async fn release_proxy_links(&self, proxy_id: InstanceId) {
		match store::links(self.db.pool(), proxy_id).await {
			Ok(links) => {
				for link in &links {
					self.release_link(link).await;
				}
			}
			Err(error) => tracing::warn!(%error, proxy = proxy_id, "could not read the proxy's links"),
		}
	}

	async fn release_link(&self, link: &LinkRow) {
		let previous =
			backend::Previous { online_mode: link.previous_online_mode.clone(), server_ip: link.previous_server_ip.clone() };
		let result = match self.get(link.server_id).await {
			Ok(server) => backend::release(&server, &previous).await,
			Err(error) => Err(error),
		};
		if let Err(error) = result {
			tracing::warn!(%error, server = link.server_id, "could not undo a proxy link in the server's config");
		}
	}

	/// Writes the proxy's port, server list and forwarding, and each linked server's side of the forwarding.
	pub(crate) async fn write_proxy_config(&self, proxy: &Instance) -> Result<()> {
		let (members, forwarding) = self.members(proxy).await?;
		let plan = ProxyPlan {
			port: proxy.port,
			forwarding,
			servers: members
				.iter()
				.map(|member| PlannedServer { name: member.link.name.clone(), port: member.server.port, fallback: member.link.fallback })
				.collect(),
		};
		let dir = &proxy.directory;
		let secret = match proxy.loader {
			Loader::Velocity => {
				let path = dir.join(velocity::CONFIG);
				let jar = dir.join(obsidian_loaders::SERVER_JAR);
				let missing = !tokio::fs::try_exists(&path).await.unwrap_or(false);
				let installed = tokio::fs::try_exists(&jar).await.unwrap_or(false);
				// Before the install finishes there is no template to start from; the launch writes the file instead.
				if !missing || installed {
					let template = if missing { velocity::default_config(&jar).await } else { None };
					backend::edit_file(&path, true, |text| velocity::edit(template.as_deref().unwrap_or(text), &plan)).await?;
				}
				match plan.servers.is_empty() {
					true => None,
					false => Some(backend::forwarding_secret(&dir.join(velocity::SECRET_FILE)).await?),
				}
			}
			_ => {
				backend::edit_file(&dir.join(bungee::CONFIG), true, |text| bungee::edit(text, &plan)).await?;
				None
			}
		};
		for member in &members {
			if let Err(error) = backend::apply(&member.server, forwarding, secret.as_deref().unwrap_or_default()).await {
				tracing::warn!(%error, server = member.server.id, "could not set up proxy forwarding on a linked server");
			}
		}
		Ok(())
	}

	/// Before a game server starts: if it is linked, its side of the forwarding is written again.
	pub(crate) async fn write_link_config(&self, server: &Instance) -> Result<()> {
		let Some(link) = store::link_of_server(self.db.pool(), server.id).await? else { return Ok(()) };
		let proxy = self.get(link.proxy_id).await?;
		let (_, forwarding) = self.members(&proxy).await?;
		let secret = match (proxy.loader, forwarding) {
			(Loader::Velocity, Forwarding::Modern) => backend::forwarding_secret(&proxy.directory.join(velocity::SECRET_FILE)).await?,
			_ => String::new(),
		};
		backend::apply(server, forwarding, &secret).await?;
		if let Err(error) = self.share_floodgate_key(&proxy, server).await {
			tracing::warn!(%error, instance = server.id, "could not copy the proxy's Floodgate key");
		}
		Ok(())
	}

	/// The Properties tab must not undo what a link set.
	pub(crate) async fn pin_link_properties(&self, server_id: InstanceId, properties: &mut BTreeMap<String, String>) -> Result<()> {
		if store::link_of_server(self.db.pool(), server_id).await?.is_some() {
			backend::pin_properties(properties);
		}
		Ok(())
	}

	/// Writes the instance's port where its server reads it: `server.properties`, or the proxy's own config.
	pub(crate) async fn sync_port_config(&self, instance: &Instance) -> Result<()> {
		if instance.loader.is_proxy() {
			return self.write_proxy_config(instance).await;
		}
		if instance.loader.is_bedrock() {
			return self.write_bedrock_properties(instance).await;
		}
		crate::properties::sync_port(&instance.directory, instance.port).await?;
		self.refresh_linked_proxy(instance.id).await;
		Ok(())
	}

	/// A linked server moved to another port, so its proxy's server list is rewritten.
	async fn refresh_linked_proxy(&self, server_id: InstanceId) {
		let Ok(Some(link)) = store::link_of_server(self.db.pool(), server_id).await else { return };
		let result = match self.get(link.proxy_id).await {
			Ok(proxy) => self.write_proxy_config(&proxy).await,
			Err(error) => Err(error),
		};
		if let Err(error) = result {
			tracing::warn!(%error, proxy = link.proxy_id, "could not update the proxy after a linked server moved");
		}
	}

	async fn members(&self, proxy: &Instance) -> Result<(Vec<Member>, Forwarding)> {
		let mut members = Vec::new();
		for link in store::links(self.db.pool(), proxy.id).await? {
			let server = self.get(link.server_id).await?;
			let fabric_proxy = backend::has_fabric_proxy(&server.directory).await;
			let support = forwarding::support(server.loader, &server.mc_version, fabric_proxy);
			members.push(Member { link, server, support });
		}
		let supports: Vec<ForwardingSupport> = members.iter().map(|member| member.support).collect();
		Ok((members, forwarding::choose(proxy.loader, &supports)))
	}
}

fn linked_server(member: Member) -> LinkedServer {
	LinkedServer {
		server_id: member.server.id,
		name: member.link.name,
		fallback: member.link.fallback,
		server_name: member.server.name,
		loader: member.server.loader,
		mc_version: member.server.mc_version,
		port: member.server.port,
		support: member.support,
	}
}

fn ensure_proxy(instance: &Instance) -> Result<()> {
	if instance.loader.is_proxy() {
		Ok(())
	} else {
		Err(CommonError::Invalid(format!("{} is not a proxy", instance.name)))
	}
}

fn valid_name(name: &str) -> Result<String> {
	let valid = name.len() <= MAX_NAME_LENGTH
		&& name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'));
	if valid {
		Ok(name.to_owned())
	} else {
		Err(CommonError::Invalid(format!(
			"'{name}' is not a valid server name; use up to {MAX_NAME_LENGTH} lowercase letters, digits, - and _"
		)))
	}
}

fn slug(name: &str) -> String {
	let mut slug = String::with_capacity(name.len());
	for c in name.chars().flat_map(char::to_lowercase) {
		if c.is_ascii_alphanumeric() {
			slug.push(c);
		} else if !slug.ends_with('-') && !slug.is_empty() {
			slug.push('-');
		}
	}
	let slug: String = slug.trim_end_matches('-').chars().take(MAX_NAME_LENGTH - 4).collect();
	if slug.is_empty() { DEFAULT_NAME.to_owned() } else { slug }
}

fn unique_name(base: &str, taken: &HashSet<String>) -> String {
	(1..).map(|n| if n == 1 { base.to_owned() } else { format!("{base}-{n}") }).find(|name| !taken.contains(name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_are_made_from_instance_names() {
		assert_eq!(slug("My Survival World!"), "my-survival-world");
		assert_eq!(slug("日本"), "server");
		let taken = HashSet::from(["lobby".to_owned(), "lobby-2".to_owned()]);
		assert_eq!(unique_name("lobby", &taken), "lobby-3");
	}

	#[test]
	fn chosen_names_are_checked() {
		assert!(valid_name("hub_1").is_ok());
		assert!(valid_name("Hub").is_err());
		assert!(valid_name("a.b").is_err());
	}

	#[test]
	fn the_first_server_is_the_fallback_when_none_is_marked() {
		let server = |name: &str, fallback| PlannedServer { name: name.into(), port: 1, fallback };
		let plan = ProxyPlan { port: 1, forwarding: Forwarding::None, servers: vec![server("a", false), server("b", false)] };
		assert_eq!(plan.fallbacks().collect::<Vec<_>>(), ["a"]);
		let plan = ProxyPlan { port: 1, forwarding: Forwarding::None, servers: vec![server("a", false), server("b", true)] };
		assert_eq!(plan.fallbacks().collect::<Vec<_>>(), ["b"]);
	}
}
