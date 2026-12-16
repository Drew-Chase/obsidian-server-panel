use actix_web::body::MessageBody;
use actix_web::dev::{ServiceRequest, ServiceResponse};
use actix_web::http::header::{
	CONTENT_SECURITY_POLICY, HeaderName, HeaderValue, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS,
	X_FRAME_OPTIONS,
};
use actix_web::middleware::Next;
use actix_web::{Error, web};

use crate::openapi::DOCS_PATH;
use crate::routes::auth::support::is_https;
use crate::state::AppState;

/// Icons come from the Iconify API, which the icon component reaches through these hosts. Fonts come from Google Fonts.
const PANEL_POLICY: &str = concat!(
	"default-src 'self'; base-uri 'self'; object-src 'none'; form-action 'self'; frame-ancestors 'self'; ",
	"frame-src 'self'; worker-src 'self' blob:; img-src 'self' https: data: blob:; ",
	"font-src 'self' data: https://fonts.gstatic.com; style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; ",
	"connect-src 'self' https://api.iconify.design https://api.simplesvg.com https://api.unisvg.com"
);
const DEV_SOURCES: &str = " ws://localhost:3000; script-src 'self' 'unsafe-inline'";
const DOCS_POLICY: &str = concat!(
	"default-src 'self'; base-uri 'self'; object-src 'none'; form-action 'self'; frame-ancestors 'self'; ",
	"script-src 'self' https://cdn.jsdelivr.net; worker-src 'self' blob:; img-src 'self' https: data: blob:; ",
	"font-src 'self' data: https://fonts.scalar.com; style-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net"
);
/// Short on purpose: it applies to every port on the host, including plain-HTTP web maps opened by the same name.
const HSTS: &str = "max-age=2592000";
const PROXIED_MAP: &str = "/map/";

pub async fn apply(req: ServiceRequest, next: Next<impl MessageBody>) -> Result<ServiceResponse<impl MessageBody>, Error> {
	let https = req.app_data::<web::Data<AppState>>().is_some_and(|state| is_https(state, req.request()));
	let policy = policy_for(req.path());
	let mut response = next.call(req).await?;
	let headers = response.headers_mut();
	let mut set = |name: HeaderName, value: HeaderValue| {
		if !headers.contains_key(&name) {
			headers.insert(name, value);
		}
	};
	if https {
		set(STRICT_TRANSPORT_SECURITY, HeaderValue::from_static(HSTS));
	}
	set(REFERRER_POLICY, HeaderValue::from_static("same-origin"));
	if let Some(policy) = policy {
		set(X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
		set(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
		set(CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy)?);
	}
	Ok(response)
}

/// Proxied maps are third-party pages that bring their own sandbox policy and don't always label their files correctly.
fn policy_for(path: &str) -> Option<String> {
	if path.starts_with("/api/") && path.contains(PROXIED_MAP) && path.contains("/t/") {
		return None;
	}
	if path.trim_end_matches('/') == DOCS_PATH {
		return Some(DOCS_POLICY.to_owned());
	}
	let dev = if crate::DEBUG { DEV_SOURCES } else { "" };
	Some(format!("{PANEL_POLICY}{dev}"))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_policy_is_a_valid_header_and_maps_keep_their_own() {
		for path in ["/", "/instances/1", DOCS_PATH] {
			let policy = policy_for(path).expect("a policy");
			assert!(policy.contains("frame-ancestors 'self'") && HeaderValue::from_str(&policy).is_ok(), "{path}");
		}
		assert!(policy_for("/api/v1/instances/1/map/bluemap/t/abc/index.html").is_none());
	}
}
