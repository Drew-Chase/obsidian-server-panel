use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use actix_web::{App, HttpServer, middleware, web};
use obsidian_router::{CertResolver, HttpRedirect, HttpsConfig, HttpsProxy, Limits, MinecraftConfig, MinecraftRouter};
use socket2::{Domain as SocketDomain, Socket, Type};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::api::{ServiceToken, configure_billing, configure_panel};
use crate::certs::{AcmeClient, CertStore, Renewal, spawn_renewal};
use crate::config::{Settings, TlsMode};
use crate::dns::{Cloudflare, DnsSync};
use crate::host::Host;
use crate::registry::{self, Registry};
use crate::runtime::{ContainerRuntime, DockerRuntime};
use crate::tiers::Tiers;

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

const API_WORKERS: usize = 2;
const LISTEN_BACKLOG: i32 = 1024;
const HTTP_LIMITS: Limits = Limits { per_ip: 64, total: 8192 };

fn context<E: std::fmt::Display>(what: &'static str) -> impl FnOnce(E) -> BoxError {
	move |error| format!("{what}: {error}").into()
}

/// Builds the DNS client when Cloudflare is configured.
pub fn dns_from(settings: &Settings) -> Result<Option<Arc<DnsSync>>, BoxError> {
	let cloudflare = &settings.config.cloudflare;
	let (Some(token), Some(zone)) = (&cloudflare.api_token, &cloudflare.zone_id) else {
		tracing::warn!("no Cloudflare token: account DNS records are not managed");
		return Ok(None);
	};
	let client = Cloudflare::new(&cloudflare.api_base, zone, token, cloudflare.ttl, cloudflare.requests_per_5min)?;
	Ok(Some(Arc::new(DnsSync::new(Arc::new(client), settings.domain.clone(), cloudflare.record_limit))))
}

/// Runs the agent until SIGINT or SIGTERM.
pub async fn run(settings: Settings) -> Result<(), BoxError> {
	let config = settings.config.clone();
	let tiers = Tiers::load(&settings.tiers_path)?;
	let registry = Registry::open(&config.data_dir.join("registry.db")).await.map_err(context("the registry could not be opened"))?;
	for account in registry.accounts().await? {
		if tiers.get(&account.tier).is_none() {
			return Err(format!("account \"{}\" is on tier \"{}\", which tiers.toml no longer defines", account.slug, account.tier).into());
		}
	}
	let runtime: Arc<dyn ContainerRuntime> = Arc::new(DockerRuntime::connect().map_err(context("Docker could not be reached"))?);
	let network = runtime.ensure_network(&config.docker.network, config.docker.subnet).await?;
	tracing::info!(network = config.docker.network, gateway = %network.gateway, subnet = %network.subnet, "hosting network ready");
	let dns = dns_from(&settings)?;
	let host = Arc::new(Host::new(settings.clone(), tiers, registry, runtime, dns.clone(), network));
	host.refresh_routes().await?;
	let shutdown = CancellationToken::new();

	let resolver = CertResolver::default();
	start_certificates(&settings, resolver.clone(), dns, shutdown.clone())?;
	start_edge(&host, &config, resolver, &shutdown)?;
	start_background(&host, &shutdown);

	let data = web::Data::from(Arc::clone(&host));
	let token = web::Data::new(ServiceToken::new(&config.service_token));
	let billing_data = data.clone();
	let billing = HttpServer::new(move || {
		App::new().app_data(billing_data.clone()).app_data(token.clone()).wrap(middleware::Logger::default()).configure(configure_billing)
	})
	.workers(API_WORKERS)
	.disable_signals()
	.bind(config.listen.billing)
	.map_err(context("the billing API could not listen"))?
	.run();
	let panel_addr = SocketAddr::from((network.gateway, config.listen.panel_port));
	let panel = HttpServer::new(move || App::new().app_data(data.clone()).wrap(middleware::Logger::default()).configure(configure_panel))
		.workers(API_WORKERS)
		.disable_signals()
		.bind(panel_addr)
		.map_err(context("the panel API could not listen on the hosting network's gateway"))?
		.run();
	tracing::info!(billing = %config.listen.billing, panel = %panel_addr, domain = %settings.domain, "obsidian-host is running");

	let (billing_handle, panel_handle) = (billing.handle(), panel.handle());
	let servers = actix_web::rt::spawn(async move { futures_util::future::join(billing, panel).await });
	wait_for_signal().await;
	tracing::info!("shutting down");
	shutdown.cancel();
	futures_util::future::join(billing_handle.stop(true), panel_handle.stop(true)).await;
	let (billing, panel) = servers.await?;
	billing?;
	panel?;
	host.registry.close().await;
	Ok(())
}

fn start_certificates(settings: &Settings, resolver: CertResolver, dns: Option<Arc<DnsSync>>, shutdown: CancellationToken) -> Result<(), BoxError> {
	let config = &settings.config;
	let store = CertStore::new(config.data_dir.join("tls"), resolver);
	let names = settings.domain.certificate_names().to_vec();
	if config.tls.mode == TlsMode::SelfSigned {
		store.self_signed(&names)?;
		tracing::warn!("serving a self-signed certificate; browsers will warn");
	}
	let acme = match (config.tls.mode, dns) {
		(TlsMode::Acme, Some(dns)) => {
			let client = AcmeClient::new(&config.tls.acme_directory, config.tls.acme_email.as_deref(), config.data_dir.join("acme"), Duration::from_secs(config.tls.propagation_secs));
			Some((client, dns))
		}
		_ => None,
	};
	spawn_renewal(Renewal { store, mode: config.tls.mode, names, renew_before_days: config.tls.renew_before_days, acme }, shutdown);
	Ok(())
}

fn start_edge(host: &Arc<Host>, config: &crate::config::HostConfig, resolver: CertResolver, shutdown: &CancellationToken) -> Result<(), BoxError> {
	let minecraft = MinecraftRouter::new(host.routes.clone(), MinecraftConfig::default());
	for addr in &config.listen.minecraft {
		if let Some(listener) = listen(*addr)? {
			let (router, shutdown) = (minecraft.clone(), shutdown.clone());
			tokio::spawn(async move { router.serve(listener, shutdown).await });
		}
	}
	let https = HttpsProxy::new(host.routes.clone(), resolver, HttpsConfig::default())?;
	for addr in &config.listen.https {
		if let Some(listener) = listen(*addr)? {
			let (proxy, shutdown) = (https.clone(), shutdown.clone());
			tokio::spawn(async move { proxy.serve(listener, shutdown).await });
		}
	}
	let redirect = HttpRedirect::new(config.public_https_port, HTTP_LIMITS, None);
	for addr in &config.listen.http {
		if let Some(listener) = listen(*addr)? {
			let (redirect, shutdown) = (redirect.clone(), shutdown.clone());
			tokio::spawn(async move { redirect.serve(listener, shutdown).await });
		}
	}
	Ok(())
}

fn start_background(host: &Arc<Host>, shutdown: &CancellationToken) {
	let config = &host.settings.config;
	let reconcile = Arc::clone(host);
	tokio::spawn(async move {
		if let Err(error) = reconcile.reconcile_all().await {
			tracing::error!(%error, "could not reconcile the account containers");
		}
	});
	let (maintenance, stop, interval) = (Arc::clone(host), shutdown.clone(), config.drift_interval());
	tokio::spawn(async move {
		loop {
			tokio::select! {
				() = stop.cancelled() => return,
				() = tokio::time::sleep(interval) => {}
			}
			if let Err(error) = maintenance.registry.prune_holds(registry::now()).await {
				tracing::warn!(%error, "could not prune expired name holds");
			}
			if let Err(error) = maintenance.refresh_routes().await {
				tracing::warn!(%error, "could not rebuild the routing table");
			}
			match maintenance.sync_dns().await {
				Ok(Some(report)) if report != Default::default() => tracing::info!(?report, "repaired DNS drift"),
				Ok(_) => {}
				Err(error) => tracing::warn!(%error, "the DNS drift pass failed"),
			}
		}
	});
	crate::disk::spawn(Arc::clone(host), Duration::from_secs(config.disk.interval_secs.max(60)), shutdown.clone());
}

/// Binds one address. IPv6 sockets are v6-only so they can sit beside an IPv4 listener on the
/// same port, and a host without IPv6 skips them.
fn listen(addr: SocketAddr) -> Result<Option<TcpListener>, BoxError> {
	let socket = Socket::new(SocketDomain::for_address(addr), Type::STREAM, None)?;
	if addr.is_ipv6() {
		socket.set_only_v6(true)?;
	}
	socket.set_reuse_address(true)?;
	socket.set_nonblocking(true)?;
	if let Err(error) = socket.bind(&addr.into()) {
		if addr.is_ipv6() && matches!(error.kind(), io::ErrorKind::AddrNotAvailable | io::ErrorKind::Unsupported) {
			tracing::warn!(%addr, %error, "IPv6 is unavailable; not listening on it");
			return Ok(None);
		}
		return Err(format!("could not listen on {addr}: {error}").into());
	}
	socket.listen(LISTEN_BACKLOG)?;
	Ok(Some(TcpListener::from_std(socket.into())?))
}

async fn wait_for_signal() {
	#[cfg(unix)]
	{
		let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) else {
			let _ = tokio::signal::ctrl_c().await;
			return;
		};
		tokio::select! {
			_ = tokio::signal::ctrl_c() => {}
			_ = term.recv() => {}
		}
	}
	#[cfg(not(unix))]
	let _ = tokio::signal::ctrl_c().await;
}
