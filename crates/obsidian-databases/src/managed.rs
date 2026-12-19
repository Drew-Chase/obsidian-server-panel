use obsidian_common::{CommonError, Result};
use percent_encoding::percent_decode_str;
use url::Url;

use crate::model::DEFAULT_PORT;
use crate::names;

/// A host given as `mysql://user:password@host:port/?name=..&public_host=..&max_databases=..`.
#[derive(Debug, PartialEq, Eq)]
pub struct ManagedHost {
	pub name: Option<String>,
	pub host: String,
	pub port: u16,
	pub username: String,
	pub password: String,
	pub public_host: Option<String>,
	pub max_databases: Option<u32>,
}

impl ManagedHost {
	pub fn parse(value: &str) -> Result<Self> {
		let invalid = |reason: &str| CommonError::Invalid(format!("OBSIDIAN_DATABASE_HOST {reason}"));
		let url = Url::parse(value).map_err(|_| invalid("is not a mysql:// URL"))?;
		if !matches!(url.scheme(), "mysql" | "mariadb") {
			return Err(invalid("must start with mysql:// or mariadb://"));
		}
		let decode = |part: &str| percent_decode_str(part).decode_utf8().map(|text| text.into_owned());
		let username = decode(url.username()).map_err(|_| invalid("has an unreadable username"))?;
		let password = decode(url.password().unwrap_or_default()).map_err(|_| invalid("has an unreadable password"))?;
		if username.is_empty() || password.is_empty() {
			return Err(invalid("needs a username and a password"));
		}
		let host = url.host_str().filter(|host| !host.is_empty()).ok_or_else(|| invalid("needs a host"))?;
		let host = host.trim_start_matches('[').trim_end_matches(']').to_owned();
		let mut managed = Self {
			name: None,
			host,
			port: url.port().unwrap_or(DEFAULT_PORT),
			username,
			password,
			public_host: None,
			max_databases: None,
		};
		for (key, value) in url.query_pairs() {
			match key.as_ref() {
				"name" => managed.name = Some(names::host_name(&value)?),
				"public_host" => managed.public_host = Some(names::address(&value, "public address")?),
				"max_databases" => {
					managed.max_databases = Some(value.parse().map_err(|_| invalid("has an invalid max_databases"))?)
				}
				_ => return Err(invalid(&format!("has an unknown option {key}"))),
			}
		}
		Ok(managed)
	}

	pub fn name<'a>(&'a self, fallback: &'a str) -> &'a str {
		self.name.as_deref().unwrap_or(fallback)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn parses_credentials_and_options() {
		let host = ManagedHost::parse("mysql://root:p%40ss@db.local:3307/?name=Local&public_host=1.2.3.4&max_databases=50")
			.unwrap();
		assert_eq!(host.username, "root");
		assert_eq!(host.password, "p@ss");
		assert_eq!(host.host, "db.local");
		assert_eq!(host.port, 3307);
		assert_eq!(host.name("Default"), "Local");
		assert_eq!(host.public_host.as_deref(), Some("1.2.3.4"));
		assert_eq!(host.max_databases, Some(50));
	}

	#[test]
	fn defaults_the_port_and_name() {
		let host = ManagedHost::parse("mariadb://admin:secret@127.0.0.1").unwrap();
		assert_eq!(host.port, DEFAULT_PORT);
		assert_eq!(host.name("Default"), "Default");
		assert_eq!(ManagedHost::parse("mysql://admin:secret@[::1]:3306").unwrap().host, "::1");
	}

	#[test]
	fn rejects_incomplete_urls() {
		assert!(ManagedHost::parse("postgres://a:b@host").is_err());
		assert!(ManagedHost::parse("mysql://a@host").is_err());
		assert!(ManagedHost::parse("mysql://a:b@host/?bogus=1").is_err());
		assert!(ManagedHost::parse("not a url").is_err());
	}
}
