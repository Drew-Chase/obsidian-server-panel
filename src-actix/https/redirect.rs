use std::sync::Arc;

use actix_web::body::{EitherBody, MessageBody};
use actix_web::dev::{ServiceRequest, ServiceResponse};
use actix_web::http::Method;
use actix_web::http::header::{HOST, LOCATION};
use actix_web::middleware::Next;
use actix_web::{Error, HttpResponse, web};

use super::settings::DEFAULT_HTTPS_PORT;
use crate::config::Config;
use crate::routes::auth::support::forwarded_https;

/// Container health checks and uptime monitors poll this over the plain port, and it reveals nothing worth encrypting.
const HEALTH_PATH: &str = "/api/v1/health";

/// Sends requests that reach the plain port to the HTTPS listener. Registered only while built-in HTTPS is on.
#[derive(Debug, Clone)]
pub struct HttpsRedirect {
	domains: Arc<[String]>,
	port: u16,
}

impl HttpsRedirect {
	pub fn from_config(config: &Config) -> Option<Self> {
		let (acme, port) = (config.acme.as_ref()?, config.https_port?);
		Some(Self { domains: acme.domain.clone().into(), port })
	}

	/// Only the certificate's own names are kept from `Host`, so the redirect can't be pointed at another site.
	fn location(&self, host: Option<&str>, path_and_query: &str) -> String {
		let requested = host.map(strip_port).map(str::to_ascii_lowercase);
		let host = requested
			.as_deref()
			.and_then(|host| self.domains.iter().find(|domain| *domain == host))
			.unwrap_or(&self.domains[0]);
		match self.port {
			DEFAULT_HTTPS_PORT => format!("https://{host}{path_and_query}"),
			port => format!("https://{host}:{port}{path_and_query}"),
		}
	}
}

fn strip_port(host: &str) -> &str {
	match host.rsplit_once(':') {
		Some((name, port)) if !name.contains(':') && port.bytes().all(|byte| byte.is_ascii_digit()) => name,
		_ => host,
	}
}

fn exempt(req: &ServiceRequest) -> bool {
	matches!(*req.method(), Method::GET | Method::HEAD) && req.path() == HEALTH_PATH
}

/// 308 keeps the method, so a form posted to the plain port is posted again over HTTPS instead of turning into a GET.
pub async fn plain_http(
	req: ServiceRequest,
	next: Next<impl MessageBody>,
) -> Result<ServiceResponse<EitherBody<impl MessageBody>>, Error> {
	let redirect = req
		.app_data::<web::Data<HttpsRedirect>>()
		.filter(|_| !req.app_config().secure() && !exempt(&req) && !forwarded_https(req.request()));
	if let Some(redirect) = redirect {
		let host = req.headers().get(HOST).and_then(|value| value.to_str().ok());
		let path = req.uri().path_and_query().map_or("/", |path| path.as_str());
		let location = redirect.location(host, path);
		let response = HttpResponse::PermanentRedirect().insert_header((LOCATION, location)).finish();
		return Ok(req.into_response(response).map_into_right_body());
	}
	next.call(req).await.map(ServiceResponse::map_into_left_body)
}

#[cfg(test)]
mod tests {
	use actix_web::http::StatusCode;
	use actix_web::test::{self as actix_test, TestRequest};
	use actix_web::{App, middleware};

	use super::*;

	fn redirect(port: u16) -> HttpsRedirect {
		HttpsRedirect { domains: vec!["panel.example.com".to_owned(), "mc.example.com".to_owned()].into(), port }
	}

	async fn call(redirect: Option<HttpsRedirect>, req: TestRequest) -> (StatusCode, Option<String>) {
		let mut app = App::new();
		if let Some(redirect) = redirect {
			app = app.app_data(web::Data::new(redirect));
		}
		let app = actix_test::init_service(app.wrap(middleware::from_fn(plain_http)).default_service(web::to(HttpResponse::Ok))).await;
		let response = actix_test::call_service(&app, req.to_request()).await;
		let location = response.headers().get(LOCATION).map(|value| value.to_str().expect("ascii").to_owned());
		(response.status(), location)
	}

	#[actix_web::test]
	async fn plain_requests_move_to_https_on_a_known_name() {
		let req = TestRequest::get().uri("/instances/4?tab=console").insert_header((HOST, "MC.example.com:1421"));
		let (status, location) = call(Some(redirect(443)), req).await;
		assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
		assert_eq!(location.as_deref(), Some("https://mc.example.com/instances/4?tab=console"));

		let req = TestRequest::post().uri("/api/v1/auth/login").insert_header((HOST, "203.0.113.7"));
		let (status, location) = call(Some(redirect(8443)), req).await;
		assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
		assert_eq!(location.as_deref(), Some("https://panel.example.com:8443/api/v1/auth/login"));

		let req = TestRequest::get().uri("/").insert_header((HOST, "evil.example.net"));
		let (_, location) = call(Some(redirect(443)), req).await;
		assert_eq!(location.as_deref(), Some("https://panel.example.com/"));
	}

	#[actix_web::test]
	async fn health_checks_and_panels_without_https_are_served() {
		let (status, location) = call(Some(redirect(443)), TestRequest::get().uri(HEALTH_PATH)).await;
		assert_eq!((status, location), (StatusCode::OK, None));
		let (status, _) = call(Some(redirect(443)), TestRequest::post().uri(HEALTH_PATH)).await;
		assert_eq!(status, StatusCode::PERMANENT_REDIRECT);
		let (status, location) = call(None, TestRequest::get().uri("/instances")).await;
		assert_eq!((status, location), (StatusCode::OK, None));
	}

	#[test]
	fn ports_are_stripped_but_ipv6_literals_kept() {
		assert_eq!(strip_port("panel.example.com:80"), "panel.example.com");
		assert_eq!(strip_port("panel.example.com"), "panel.example.com");
		assert_eq!(strip_port("::1"), "::1");
	}

	#[test]
	fn built_only_while_https_is_on() {
		assert!(HttpsRedirect::from_config(&Config::default()).is_none());
	}
}
