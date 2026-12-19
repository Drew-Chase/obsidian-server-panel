use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use moka::future::Cache;
use obsidian_common::UserId;
use webauthn_rs::prelude::{DiscoverableAuthentication, PasskeyRegistration, Url, Webauthn, WebauthnBuilder};
pub use webauthn_rs::prelude::{PublicKeyCredential, RegisterPublicKeyCredential};

const CEREMONY_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_PENDING_CEREMONIES: u64 = 10_000;
const RP_NAME: &str = "Obsidian";

/// The site passkeys are bound to. Browsers offer passkeys only to an HTTPS page on a domain name, so a public URL over
/// plain HTTP or at a bare IP address cannot have them.
pub struct RelyingParty {
	pub(crate) webauthn: Webauthn,
	id: String,
	origin: String,
}

impl RelyingParty {
	pub fn from_public_url(public_url: &str) -> Option<Self> {
		let url = Url::parse(public_url).ok()?;
		if url.scheme() != "https" {
			return None;
		}
		let id = url.domain()?.to_ascii_lowercase();
		let origin = url.origin().ascii_serialization();
		let webauthn = WebauthnBuilder::new(&id, &Url::parse(&origin).ok()?)
			.ok()?
			.rp_name(RP_NAME)
			.timeout(CEREMONY_TTL)
			.build()
			.ok()?;
		Some(Self { webauthn, id, origin })
	}

	pub fn id(&self) -> &str {
		&self.id
	}

	/// The only page origin the passkey prompts work on.
	pub fn origin(&self) -> &str {
		&self.origin
	}
}

pub(crate) struct Registration {
	pub user_id: UserId,
	pub rp_id: String,
	pub state: PasskeyRegistration,
}

/// Passkey prompts the browser has been sent and not answered yet, keyed by a random ceremony id. Kept in memory only, so a
/// panel restart simply asks the user to try again.
#[derive(Clone)]
pub(crate) struct Ceremonies {
	pub registrations: Cache<String, Arc<Registration>>,
	pub sign_ins: Cache<String, Arc<DiscoverableAuthentication>>,
}

impl Default for Ceremonies {
	fn default() -> Self {
		Self { registrations: pending_cache(), sign_ins: pending_cache() }
	}
}

impl fmt::Debug for Ceremonies {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("Ceremonies")
			.field("registrations", &self.registrations.entry_count())
			.field("sign_ins", &self.sign_ins.entry_count())
			.finish()
	}
}

fn pending_cache<V: Send + Sync + 'static>() -> Cache<String, Arc<V>> {
	Cache::builder().max_capacity(MAX_PENDING_CEREMONIES).time_to_live(CEREMONY_TTL).build()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn needs_https_on_a_domain() {
		assert!(RelyingParty::from_public_url("http://panel.example.com").is_none());
		assert!(RelyingParty::from_public_url("https://203.0.113.7").is_none());
		assert!(RelyingParty::from_public_url("https://[2001:db8::1]:8080").is_none());
		assert!(RelyingParty::from_public_url("not a url").is_none());
	}

	#[test]
	fn binds_to_the_public_origin() {
		let rp = RelyingParty::from_public_url("https://Panel.Example.com:8443/obsidian").expect("usable public URL");
		assert_eq!(rp.id(), "panel.example.com");
		assert_eq!(rp.origin(), "https://panel.example.com:8443");
		let rp = RelyingParty::from_public_url("https://localhost").expect("localhost is a domain");
		assert_eq!(rp.origin(), "https://localhost");
	}
}
