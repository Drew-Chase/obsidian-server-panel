use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use obsidian_host::config::HostConfig;
use obsidian_host::tiers::Tiers;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "obsidian-host", version, about = "Runs Obsidian account containers, their DNS, certificate and edge routers")]
struct Cli {
	/// The TOML config file. Defaults to OBSIDIAN_HOST_CONFIG, then /etc/obsidian-host/host.toml.
	#[arg(long, global = true)]
	config: Option<PathBuf>,
	#[command(subcommand)]
	command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
	/// Run the agent (the default).
	Serve,
	/// Check the config and tiers.toml, then exit.
	CheckConfig,
	/// Print the OpenAPI document of both APIs.
	Openapi,
}

fn main() -> ExitCode {
	let cli = Cli::parse();
	tracing_subscriber::fmt().with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))).init();
	if matches!(cli.command, Some(Command::Openapi)) {
		println!("{}", serde_json::to_string_pretty(&obsidian_host::api::document()).expect("the OpenAPI document serialises"));
		return ExitCode::SUCCESS;
	}
	let settings = match HostConfig::load(cli.config.as_deref()).and_then(|(config, file)| config.validate(&file)) {
		Ok(settings) => settings,
		Err(error) => {
			tracing::error!(%error, "the configuration is not valid");
			return ExitCode::FAILURE;
		}
	};
	if matches!(cli.command, Some(Command::CheckConfig)) {
		return match Tiers::load(&settings.tiers_path) {
			Ok(tiers) => {
				println!("domain {}, {} tiers, port pool {}", settings.domain, tiers.all().len(), settings.config.docker.port_pool);
				ExitCode::SUCCESS
			}
			Err(error) => {
				tracing::error!(%error, "tiers.toml is not valid");
				ExitCode::FAILURE
			}
		};
	}
	let runtime = || tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the Tokio runtime starts");
	match actix_web::rt::System::with_tokio_rt(runtime).block_on(obsidian_host::serve::run(settings)) {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			tracing::error!(%error, "obsidian-host stopped");
			ExitCode::FAILURE
		}
	}
}
