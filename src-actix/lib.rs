mod auth;
mod cli;
mod config;
mod crash_notice;
mod csrf;
mod database_cleanup;
mod deleted_recovery;
mod disk_monitor;
mod email;
mod error;
mod https;
mod hosting;
mod offsite_jobs;
mod openapi;
mod public_url;
mod routes;
mod schedule_executor;
mod schedule_notice;
mod service;
mod start_hook;
mod restore_recovery;
mod security_headers;
mod setup_code;
mod shutdown;
mod sftp_auth;
mod sftp_supervisor;
mod state;
mod util;
mod wake_activity;
mod ws;

#[cfg(feature = "tray")]
mod tray;
#[cfg(feature = "updater")]
mod updater;

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use actix_web::{App, HttpResponse, HttpServer, middleware, web};
use clap::Parser;
use color_eyre::Result;
use obsidian_instances::PortUse;
use serde_json::json;
use tokio::sync::oneshot;
use tracing::{debug, info};
use util::asset_endpoint::AssetsAppConfig;
use vite_actix::start_vite_server;

use crate::cli::{Cli, Command};
use crate::config::Config;
use crate::service::ServiceAction;
use crate::sftp_supervisor::SftpSupervisor;
use crate::shutdown::Shutdown;
use crate::state::AppState;

pub static DEBUG: bool = cfg!(debug_assertions);
const EMBEDDED_UI_VAR: &str = "OBSIDIAN_EMBEDDED_UI";
const FLUSH_INTERVAL: Duration = Duration::from_secs(30);
const JSON_BODY_LIMIT: usize = 2 * 1024 * 1024;
const LOGS_DIR: &str = "logs";

pub fn main() -> Result<()> {
	color_eyre::install()?;
	let command = Cli::parse().command.unwrap_or(Command::Serve { headless: false });
	match command {
		Command::Serve { headless } => {
			setup_logging(Some(LOGS_DIR.into()))?;
			let config = Config::load()?;
			serve_foreground(config, headless)
		}
		Command::Runner { instance } => {
			setup_logging(Some(format!("{LOGS_DIR}/runner-{instance}")))?;
			Ok(runtime()?.block_on(obsidian_runner::run(instance, env!("CARGO_PKG_VERSION")))?)
		}
		Command::Service { action: ServiceAction::Run } => {
			#[cfg(feature = "service")]
			Config::override_data_dir(service::service_root()?);
			setup_logging(Some(LOGS_DIR.into()))?;
			service::dispatch(|shutdown| serve_blocking(Config::load()?, shutdown))
		}
		Command::Service { action } => {
			setup_logging(None)?;
			service::run(action)
		}
		Command::Database { action } => {
			setup_logging(None)?;
			runtime()?.block_on(cli::database::run(action))
		}
		Command::SetupCode => cli::setup_code::run(),
		Command::ResetPassword { username } => {
			setup_logging(None)?;
			runtime()?.block_on(cli::reset_password::run(&username))
		}
		Command::SandboxExec(args) => Err(obsidian_sandbox::exec(args).into()),
	}
}

fn setup_logging(relative: Option<String>) -> Result<()> {
	let dir = relative.map(|relative| Config::data_dir().join(relative));
	util::logging::setup_logging(dir.as_deref())
}

fn runtime() -> Result<tokio::runtime::Runtime> {
	Ok(tokio::runtime::Builder::new_multi_thread().enable_all().build()?)
}

#[cfg(feature = "tray")]
fn serve_foreground(config: Config, headless: bool) -> Result<()> {
	if headless {
		return serve_blocking(config, oneshot::channel().1);
	}
	let url = panel_url(&config);
	let (data_dir, preset) = (config.data_dir.clone(), config.setup_code.clone());
	let setup_link = move || preset.clone().or_else(|| setup_code::read(&data_dir).ok().flatten());
	tray::run(&url, setup_link, move |shutdown| serve_blocking(config, shutdown))
}

#[cfg(not(feature = "tray"))]
fn serve_foreground(config: Config, _headless: bool) -> Result<()> {
	serve_blocking(config, oneshot::channel().1)
}

#[cfg(feature = "tray")]
fn panel_url(config: &Config) -> String {
	if let Some(url) = &config.public_url {
		return url.clone();
	}
	let host = match config.bind.as_str() {
		"0.0.0.0" | "::" => "localhost",
		bind => bind,
	};
	format!("http://{host}:{}", config.port)
}

/// Debug builds proxy the page to Vite, unless `OBSIDIAN_EMBEDDED_UI` asks for the built UI, as the browser tests do.
pub(crate) fn serves_vite() -> bool {
	static VITE: LazyLock<bool> = LazyLock::new(|| DEBUG && std::env::var_os(EMBEDDED_UI_VAR).is_none());
	*VITE
}

fn serve_blocking(config: Config, shutdown: oneshot::Receiver<()>) -> Result<()> {
	actix_web::rt::System::new().block_on(serve(config, shutdown))
}

async fn serve(config: Config, shutdown: oneshot::Receiver<()>) -> Result<()> {
	let (bind, port) = (config.bind.clone(), config.port);
	let (sftp_ip, sftp_port): (IpAddr, u16) = (config.bind.parse()?, config.sftp_port);
	let state = AppState::new(config).await?;
	routes::settings::seed_from_config(&state).await?;
	state.instances.pin_port_ranges(&state.config.port_ranges)?;
	let https_port = state.config.https_port.unwrap_or(0);
	let system_ports = [(PortUse::Panel, port), (PortUse::PanelHttps, https_port), (PortUse::Sftp, sftp_port)];
	state.instances.reserve_system_ports(&system_ports).await?;
	state.instances.reconcile_ports().await;
	state.instances.apply_pinned_port_ranges().await;
	let flusher = state.db.spawn_flusher(FLUSH_INTERVAL);
	warn_about_stop_grace(&state).await;
	let shutdown_sequence = Shutdown::default();
	state.db.spawn_daily_copies();
	state.activity.spawn_pruner();
	state.db.spawn_pruner();
	announce_recovery(&state).await;
	announce_account_conflicts(&state).await;
	if let Err(error) = state.instances.reattach_all().await {
		tracing::error!(%error, "failed to reattach running servers");
	}
	restore_recovery::resume_interrupted(&state).await;
	state.scheduler.spawn();
	state.webhooks.spawn(&state.bus, Arc::clone(&state.instances));
	disk_monitor::spawn(state.clone());
	hosting::spawn_quotas(state.clone());
	state.instances.spawn_route_sync();
	let instances = Arc::clone(&state.instances);
	actix_web::rt::spawn(async move {
		if let Err(error) = instances.start_auto_start().await {
			tracing::error!(%error, "auto-start failed");
		}
		if let Err(error) = instances.rest_all().await {
			tracing::error!(%error, "could not put the servers with wake on join to sleep");
		}
	});
	let sftp = SftpSupervisor::spawn(state.clone(), SocketAddr::new(sftp_ip, sftp_port));
	#[cfg(feature = "updater")]
	updater::spawn_background_checks();

	let tls = https::prepare(&state)?;
	let redirect = https::redirect::HttpsRedirect::from_config(&state.config).map(web::Data::new);
	let data = web::Data::new(state.clone());
	let mut server = HttpServer::new(move || {
		let mut app = App::new().app_data(data.clone()).app_data(json_config(JSON_BODY_LIMIT));
		if let Some(redirect) = &redirect {
			app = app.app_data(redirect.clone());
		}
		app.wrap(middleware::from_fn(csrf::verify_origin))
			.wrap(middleware::from_fn(https::redirect::plain_http))
			// Map proxy paths carry a one-hour token, and Prometheus scrapes would flood the log, so both stay out of it.
			.wrap(middleware::Logger::default().exclude_regex(r"/map/[^/]+/t/").exclude("/api/v1/metrics").exclude(obsidian_auth::OIDC_CALLBACK_PATH))
			.wrap(middleware::from_fn(security_headers::apply))
			.configure(routes::configure)
			.configure(openapi::configure)
			.configure_frontend_routes()
	})
	.workers(4)
	.bind((bind.as_str(), port))?;
	if let Some(https::TlsListener { port: https_port, config, renewals }) = tls {
		server = server.bind_rustls_0_23((bind.as_str(), https_port), config)?;
		info!("Serving HTTPS on port {https_port}; http://{bind}:{port} redirects to it");
		renewals.spawn(&state);
	}
	let server = server.run();
	shutdown_sequence.on_signal(state.clone());
	let handle = server.handle();
	actix_web::rt::spawn(async move {
		if shutdown.await.is_ok() {
			handle.stop(true).await;
		}
	});

	info!(
		"Starting {} server at http://{bind}:{port}...",
		if DEBUG { "development" } else { "production" },
	);
	announce_setup(&state).await?;
	let vite = serves_vite()
		.then(start_vite_server)
		.and_then(|started| started.inspect_err(|error| tracing::error!(%error, "failed to start vite")).ok());

	let result = server.await;
	if let Some(mut vite) = vite {
		let _ = vite.kill();
		let _ = vite.wait();
	}
	if let Some(sftp) = sftp {
		sftp.stop();
	}
	shutdown_sequence.run(&state).await;
	let flushed = state.db.flush().await;
	flusher.abort();
	flushed?;
	debug!("Server stopped");
	Ok(result?)
}

async fn warn_about_stop_grace(state: &AppState) {
	match routes::settings::effective_stop_timeout_secs(state).await {
		Ok(secs) => shutdown::warn_if_exceeds_grace(&state.config, secs),
		Err(error) => tracing::warn!(%error, "could not read the stop timeout"),
	}
}

async fn announce_recovery(state: &AppState) {
	let Some(recovery) = state.db.recovery() else { return };
	let body = format!(
		"The database file was unreadable when the panel started, so the copy {} was used instead. Changes made after it are missing. \
		 The damaged file was kept as {}.",
		recovery.copy,
		recovery.damaged.display()
	);
	if let Err(error) = state.auth.notify_admins("database", "The panel database was recovered", &body).await {
		tracing::warn!(%error, "could not notify the administrators about the recovered database");
	}
}

async fn announce_account_conflicts(state: &AppState) {
	match state.auth.report_account_conflicts().await {
		Ok(conflicts) => {
			for conflict in conflicts {
				match conflict.replacement {
					Some(replacement) => tracing::warn!(
						user = conflict.user_id,
						"username {} matched another account, so it was renamed to {replacement}",
						conflict.previous
					),
					None => tracing::warn!(
						user = conflict.user_id,
						"email address {} was also set on another account, so it was removed from this one",
						conflict.previous
					),
				}
			}
		}
		Err(error) => tracing::warn!(%error, "could not report duplicate usernames and email addresses"),
	}
}

async fn announce_setup(state: &AppState) -> Result<()> {
	if state.auth.setup_required().await? {
		let code = setup_code::ensure(state.paths.data_dir(), state.config.setup_code.as_deref())?;
		info!("This panel is not set up yet. Setup code: {code}");
	} else {
		setup_code::discard(state.paths.data_dir());
	}
	Ok(())
}

pub(crate) fn json_config(limit: usize) -> web::JsonConfig {
	web::JsonConfig::default().limit(limit).error_handler(|err, _req| {
		let body = json!({ "error": err.to_string() });
		actix_web::error::InternalError::from_response(err, HttpResponse::BadRequest().json(body)).into()
	})
}
