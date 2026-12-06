mod bootstrap;
mod ftb;
mod launch;
mod scripts;
#[cfg(test)]
mod tests;

pub use bootstrap::{run_installers, run_script};
pub use ftb::{ids_from_name, ids_from_script};
pub use launch::detect_launch;
pub use scripts::{BOOTSTRAP_SCRIPTS, ScriptScan, directory_digest, installed_scripts, scan_script, scripts_digest, sha256_hex};
