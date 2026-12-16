use std::path::{Path, PathBuf};

use clap::Subcommand;
use color_eyre::Result;
use color_eyre::eyre::{WrapErr, ensure};
use obsidian_common::Paths;
use obsidian_db::Copies;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum DatabaseAction {
	/// List the copies the panel has made
	List,
	/// Save the database to a file
	Backup { file: PathBuf },
	/// Replace the database with a copy, given by name or as a file
	Restore { copy: PathBuf },
}

pub async fn run(action: DatabaseAction) -> Result<()> {
	let paths = Paths::new(Config::load()?.data_dir)?;
	let copies = Copies::new(&paths)?;
	match action {
		DatabaseAction::List => {
			for copy in copies.list()? {
				println!("{}  {}  {} KiB", copy.created_at.format("%Y-%m-%d %H:%M UTC"), copy.name, copy.size.div_ceil(1024));
			}
		}
		DatabaseAction::Backup { file } => {
			ensure!(!file.exists(), "{} already exists", file.display());
			copies.export(&paths.database_file(), &file).await.wrap_err("the database could not be saved")?;
			println!("Saved to {}. Keep it private, and keep secret.key from the data directory with it.", file.display());
		}
		DatabaseAction::Restore { copy } => {
			copies.stage(&locate(&copies, &copy)).await?;
			println!("The copy is ready. Start or restart the panel to use it. Everyone will have to sign in again.");
		}
	}
	Ok(())
}

fn locate(copies: &Copies, copy: &Path) -> PathBuf {
	copy.to_str().and_then(|name| copies.path(name).ok()).unwrap_or_else(|| copy.to_path_buf())
}
