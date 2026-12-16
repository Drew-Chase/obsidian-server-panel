use color_eyre::Result;
use color_eyre::eyre::eyre;

use crate::config::Config;
use crate::setup_code;

pub fn run() -> Result<()> {
	let config = Config::load()?;
	let code = match config.setup_code {
		Some(code) => code,
		None => setup_code::read(&config.data_dir)?
			.ok_or_else(|| eyre!("no setup code is waiting. Start the panel first, or setup is already finished"))?,
	};
	println!("{code}");
	Ok(())
}
