use std::sync::LazyLock;
use std::time::Duration;

use openidconnect::{HttpRequest, HttpResponse};
use reqwest::redirect::Policy;

const TIMEOUT: Duration = Duration::from_secs(15);
const USER_AGENT: &str = "Obsidian";

/// Redirects are refused so a provider can't bounce the panel's requests to another host.
static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
	reqwest::Client::builder()
		.redirect(Policy::none())
		.timeout(TIMEOUT)
		.user_agent(USER_AGENT)
		.build()
		.unwrap_or_default()
});

pub(super) async fn send(request: HttpRequest) -> Result<HttpResponse, reqwest::Error> {
	let response = CLIENT.execute(reqwest::Request::try_from(request)?).await?;
	let status = response.status();
	let headers = response.headers().clone();
	let mut out = HttpResponse::new(response.bytes().await?.to_vec());
	*out.status_mut() = status;
	*out.headers_mut() = headers;
	Ok(out)
}
