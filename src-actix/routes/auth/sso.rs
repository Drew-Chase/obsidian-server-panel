use actix_web::cookie::time::Duration as CookieDuration;
use actix_web::cookie::{Cookie, SameSite};
use actix_web::http::header::LOCATION;
use actix_web::{HttpRequest, HttpResponse, HttpResponseBuilder, web};
use obsidian_auth::{OIDC_CALLBACK_PATH, SsoIntent, SsoOutcome, SsoStart};
use obsidian_common::CommonError;
use serde::Deserialize;
use utoipa::IntoParams;

use super::support::{client, is_https, request_host, session_cookie};
use crate::error::ApiResult;
use crate::state::AppState;

const BINDING_COOKIE: &str = "obsidian_sso";
const BINDING_COOKIE_PATH: &str = "/api/v1/auth/oidc";
const BINDING_TTL_SECS: i64 = 10 * 60;
const START_PATH: &str = "/api/v1/auth/oidc/start";
const LOGIN_PAGE: &str = "/login";
const ACCOUNT_PAGE: &str = "/settings/account";

#[derive(Debug, Deserialize, IntoParams)]
pub struct StartQuery {
	/// A panel path to open after signing in. Anything else opens the dashboard.
	pub next: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct CallbackQuery {
	pub state: Option<String>,
	pub code: Option<String>,
	/// Set by the provider when it did not sign the user in.
	pub error: Option<String>,
}

/// The provider's callback under the public URL. Single sign-on needs one, because the provider only sends users back to
/// an address registered with it.
pub fn callback_url(state: &AppState) -> Option<String> {
	state.public_url.get().map(|url| format!("{url}{OIDC_CALLBACK_PATH}"))
}

/// Only same-site paths, so the sign-in can't be turned into a redirect to another site.
fn safe_next(next: Option<&str>) -> String {
	match next {
		Some(next)
			if next.starts_with('/')
				&& !next.starts_with("//")
				&& !next.starts_with("/api/")
				&& !next.chars().any(|c| c == '\\' || c.is_whitespace() || c.is_control()) =>
		{
			next.to_owned()
		}
		_ => "/".to_owned(),
	}
}

fn redirect(to: &str) -> HttpResponseBuilder {
	let mut response = HttpResponse::Found();
	response.insert_header((LOCATION, to.to_owned()));
	response
}

fn failed(page: &str, code: &str) -> HttpResponse {
	redirect(&format!("{page}?sso_error={code}")).finish()
}

pub fn binding_cookie(state: &AppState, req: &HttpRequest, value: String, max_age: CookieDuration) -> Cookie<'static> {
	Cookie::build(BINDING_COOKIE, value)
		.path(BINDING_COOKIE_PATH)
		.http_only(true)
		.same_site(SameSite::Lax)
		.secure(is_https(state, req))
		.max_age(max_age)
		.finish()
}

/// Starts a single sign-on trip for the browser, which must be on the public URL so the provider sends it back there.
pub async fn begin(state: &AppState, req: &HttpRequest, intent: SsoIntent) -> ApiResult<(SsoStart, Cookie<'static>)> {
	let callback = callback_url(state)
		.ok_or_else(|| CommonError::Invalid("single sign-on needs the panel's public URL, set it in Settings".into()))?;
	if !state.public_url.has_authority(&request_host(req)) {
		return Err(CommonError::Conflict(format!(
			"open the panel at {} to use single sign-on",
			state.public_url.get().unwrap_or_default()
		))
		.into());
	}
	let start = state.auth.begin_sso(&callback, intent).await?;
	let cookie = binding_cookie(state, req, start.binding.clone(), CookieDuration::seconds(BINDING_TTL_SECS));
	Ok((start, cookie))
}

#[utoipa::path(
	get,
	path = "/api/v1/auth/oidc/start",
	tag = "auth",
	params(StartQuery),
	responses(
		(status = 302, description = "Sends the browser to the provider, or back to the sign-in page with `sso_error` when single sign-on can't start"),
		(status = 429, description = "Too many attempts")
	)
)]
pub async fn start(state: web::Data<AppState>, req: HttpRequest, query: web::Query<StartQuery>) -> HttpResponse {
	let next = safe_next(query.next.as_deref());
	if let Some(public) = state.public_url.get()
		&& !state.public_url.has_authority(&request_host(&req))
		&& let Ok(mut url) = reqwest::Url::parse(&format!("{public}{START_PATH}"))
	{
		url.query_pairs_mut().append_pair("next", &next);
		return redirect(url.as_str()).finish();
	}
	match begin(&state, &req, SsoIntent::SignIn { next }).await {
		Ok((start, cookie)) => redirect(&start.url).cookie(cookie).finish(),
		Err(error) => {
			tracing::warn!(%error, "single sign-on could not start");
			failed(LOGIN_PAGE, "unavailable")
		}
	}
}

#[utoipa::path(
	get,
	path = "/api/v1/auth/oidc/callback",
	tag = "auth",
	params(CallbackQuery),
	responses((status = 302, description = "Signed in with the session cookie set, or sent back with `sso_error` naming why not"))
)]
pub async fn callback(state: web::Data<AppState>, req: HttpRequest, query: web::Query<CallbackQuery>) -> HttpResponse {
	let clear = binding_cookie(&state, &req, String::new(), CookieDuration::ZERO);
	let (Some(flow), Some(code)) = (query.state.as_deref(), query.code.as_deref()) else {
		let linking = match query.state.as_deref() {
			Some(flow) => state.auth.abandon_sso(flow).await,
			None => false,
		};
		let reason = match query.error.as_deref() {
			Some("access_denied") => "cancelled",
			Some(_) => "provider",
			None => "expired",
		};
		let mut response = failed(if linking { ACCOUNT_PAGE } else { LOGIN_PAGE }, reason);
		let _ = response.add_cookie(&clear);
		return response;
	};
	let binding = req.cookie(BINDING_COOKIE).map(|cookie| cookie.value().to_owned());
	match state.auth.finish_sso(flow, code, binding.as_deref(), &client(&req)).await {
		Ok(SsoOutcome::SignedIn { session_token, next, .. }) => {
			redirect(&next).cookie(session_cookie(&state, &req, session_token)).cookie(clear).finish()
		}
		Ok(SsoOutcome::Linked { .. }) => redirect(&format!("{ACCOUNT_PAGE}?sso=linked")).cookie(clear).finish(),
		Err(error) => {
			tracing::info!(%error, "single sign-on was refused");
			let mut response = failed(if error.linking { ACCOUNT_PAGE } else { LOGIN_PAGE }, error.failure.code());
			let _ = response.add_cookie(&clear);
			response
		}
	}
}

#[cfg(test)]
mod tests {
	use super::safe_next;

	#[test]
	fn next_stays_on_the_panel() {
		assert_eq!(safe_next(Some("/instances/3?tab=console")), "/instances/3?tab=console");
		for unsafe_next in [
			"https://evil.example",
			"//evil.example",
			"/\\evil.example",
			"/\t/evil.example",
			"/\n/evil.example",
			"/ /evil.example",
			"/api/v1/auth/logout",
			"instances",
		] {
			assert_eq!(safe_next(Some(unsafe_next)), "/", "{unsafe_next}");
		}
		assert_eq!(safe_next(None), "/");
	}
}
