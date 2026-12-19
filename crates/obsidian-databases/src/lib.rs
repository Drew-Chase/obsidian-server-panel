//! Per-server MySQL and MariaDB databases on hosts an administrator configures.

mod databases;
mod dump;
mod managed;
mod manager;
mod model;
mod names;
mod server;
mod store;
#[cfg(test)]
mod tests;

pub use dump::dump_dir;
pub use manager::{DEFAULT_LIMIT, DatabaseManager};
pub use model::{
	DatabaseHost, DatabaseLimit, DatabaseOverview, DefaultLimit, HostCheck, HostInput, HostOption, InstanceDatabase,
	NewDatabase,
};
