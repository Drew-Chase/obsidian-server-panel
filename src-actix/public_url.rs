use std::sync::{Arc, PoisonError, RwLock};

use actix_web::http::Uri;
use obsidian_auth::AuthService;
use obsidian_common::Result;

pub const PUBLIC_URL_KEY: &str = "public_url";

/// The origin users reach the panel at. `OBSIDIAN_PUBLIC_URL` wins over the address saved in the panel.
#[derive(Clone)]
pub struct PublicUrl {
	configured: Option<Arc<str>>,
	saved: Arc<RwLock<Option<String>>>,
}

impl PublicUrl {
	pub async fn load(configured: Option<&str>, auth: &AuthService) -> Result<Self> {
		Ok(Self {
			configured: configured.map(|url| url.trim().trim_end_matches('/').into()),
			saved: Arc::new(RwLock::new(auth.setting(PUBLIC_URL_KEY).await?)),
		})
	}

	pub async fn save(&self, auth: &AuthService, url: Option<String>) -> Result<()> {
		match &url {
			Some(url) => auth.set_setting(PUBLIC_URL_KEY, url).await?,
			None => auth.delete_setting(PUBLIC_URL_KEY).await?,
		}
		*self.saved.write().unwrap_or_else(PoisonError::into_inner) = url;
		Ok(())
	}

	pub fn get(&self) -> Option<String> {
		self.configured.as_deref().map(str::to_owned).or_else(|| self.saved())
	}

	pub fn saved(&self) -> Option<String> {
		self.saved.read().unwrap_or_else(PoisonError::into_inner).clone()
	}

	pub fn is_https(&self) -> bool {
		self.get().is_some_and(|url| url.starts_with("https://"))
	}

	pub fn has_authority(&self, authority: &str) -> bool {
		self.get()
			.and_then(|url| url.parse::<Uri>().ok())
			.and_then(|uri| uri.authority().map(|own| own.as_str().eq_ignore_ascii_case(authority)))
			.unwrap_or(false)
	}
}
