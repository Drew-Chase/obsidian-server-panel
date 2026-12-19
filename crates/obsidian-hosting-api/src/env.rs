//! Variables the host agent injects into an account container and the panel reads.

pub const HOSTED_DOMAIN: &str = "OBSIDIAN_HOSTED_DOMAIN";
pub const HOSTED_ACCOUNT: &str = "OBSIDIAN_HOSTED_ACCOUNT";
pub const HOST_AGENT_URL: &str = "OBSIDIAN_HOST_AGENT_URL";
pub const HOST_AGENT_TOKEN: &str = "OBSIDIAN_HOST_AGENT_TOKEN";
/// The `Extra` ports, in the format `account::parse_port_list` reads.
pub const PUBLISHED_PORTS: &str = "OBSIDIAN_PUBLISHED_PORTS";
pub const SFTP_PUBLIC_PORT: &str = "OBSIDIAN_SFTP_PUBLIC_PORT";
/// `AccountLimits::memory_mb`, the heap budget, not the container limit.
pub const MEMORY_LIMIT_MB: &str = "OBSIDIAN_MEMORY_LIMIT_MB";
pub const DISK_QUOTA_GB: &str = "OBSIDIAN_DISK_QUOTA_GB";
pub const PUBLIC_URL: &str = "OBSIDIAN_PUBLIC_URL";
pub const TRUSTED_PROXIES: &str = "OBSIDIAN_TRUSTED_PROXIES";
pub const ADMIN_USERNAME: &str = "OBSIDIAN_ADMIN_USERNAME";
pub const ADMIN_EMAIL: &str = "OBSIDIAN_ADMIN_EMAIL";
pub const ADMIN_PASSWORD: &str = "OBSIDIAN_ADMIN_PASSWORD";
