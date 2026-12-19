use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{CommonError, Result};
use obsidian_hosting_api::{AccountInfo, RouteSet, RouteStatusReport, paths};
use reqwest::{Method, RequestBuilder};
use serde::de::DeserializeOwned;

const TIMEOUT: Duration = Duration::from_secs(15);

/// Talks to the `obsidian-host` agent's panel API with this account's token. The agent takes the account from the
/// token, so nothing here names it.
#[derive(Clone)]
pub struct AgentClient {
	http: reqwest::Client,
	base: Arc<str>,
	token: Arc<str>,
}

impl fmt::Debug for AgentClient {
	fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
		f.debug_struct("AgentClient").field("base", &self.base).field("token", &"<redacted>").finish()
	}
}

impl AgentClient {
	pub fn new(base: &str, token: &str) -> Result<Self> {
		let base = base.trim().trim_end_matches('/');
		let valid = reqwest::Url::parse(base).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host());
		if !valid {
			return Err(CommonError::Invalid(format!("the host agent address {base} is not an http(s) URL")));
		}
		if token.trim().is_empty() {
			return Err(CommonError::Invalid("the host agent token is empty".into()));
		}
		let http = reqwest::Client::builder()
			.timeout(TIMEOUT)
			.build()
			.map_err(|error| CommonError::Other(format!("could not build the host agent client: {error}")))?;
		Ok(Self { http, base: base.into(), token: token.trim().into() })
	}

	/// Replaces the account's whole routing table and returns what the agent made of it.
	pub async fn push_routes(&self, routes: &RouteSet) -> Result<RouteStatusReport> {
		self.send(self.request(Method::PUT, paths::panel::ROUTES).json(routes)).await
	}

	pub async fn route_status(&self) -> Result<RouteStatusReport> {
		self.send(self.request(Method::GET, paths::panel::ROUTE_STATUS)).await
	}

	pub async fn account(&self) -> Result<AccountInfo> {
		self.send(self.request(Method::GET, paths::panel::ACCOUNT)).await
	}

	fn request(&self, method: Method, path: &str) -> RequestBuilder {
		self.http.request(method, format!("{}{path}", self.base)).bearer_auth(&self.token)
	}

	async fn send<T: DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
		let failed = |error: reqwest::Error| CommonError::Other(format!("the host agent could not be reached: {}", error.without_url()));
		let response = request.send().await.map_err(failed)?;
		let status = response.status();
		if !status.is_success() {
			let body = response.text().await.unwrap_or_default();
			let reason = body.trim().chars().take(300).collect::<String>();
			return Err(CommonError::Other(format!("the host agent answered {status}: {reason}")));
		}
		response.json().await.map_err(failed)
	}
}
