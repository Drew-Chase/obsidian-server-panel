use actix_web::HttpRequest;
use actix_web::http::Method;

/// Every route under these checks the caller's permission on one server, which a limited token narrows.
const SERVER_ROUTES: [&str; 2] = ["/api/v1/instances/{", "/api/v1/schedules/{"];

/// Reads that reveal nothing about other servers or the account.
const SHARED_READS: [&str; 7] = [
	"/api/v1/instances",
	"/api/v1/auth/me",
	"/api/v1/permissions",
	"/api/v1/ws",
	"/api/v1/content/",
	"/api/v1/loaders",
	"/api/v1/java",
];

/// A token limited to some permissions or servers may only use routes scoped to a server, plus a few harmless reads.
/// Everything else is refused, including routes added later, so a limited token can never manage the account, mint an
/// unlimited token, create servers or act as an administrator.
pub fn limited_token_allowed(req: &HttpRequest) -> bool {
	req.match_pattern().is_some_and(|pattern| allowed(req.method(), &pattern))
}

fn allowed(method: &Method, pattern: &str) -> bool {
	if SERVER_ROUTES.iter().any(|prefix| pattern.starts_with(prefix)) {
		return true;
	}
	method == Method::GET && SHARED_READS.iter().any(|prefix| pattern.starts_with(prefix))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn server_routes_are_open_to_limited_tokens() {
		for pattern in ["/api/v1/instances/{id}/power", "/api/v1/instances/{id}/files/content", "/api/v1/schedules/{id}/run"] {
			assert!(allowed(&Method::POST, pattern), "{pattern}");
		}
		assert!(allowed(&Method::GET, "/api/v1/instances"));
		assert!(allowed(&Method::GET, "/api/v1/ws"));
		assert!(allowed(&Method::GET, "/api/v1/content/{platform}/projects/{id}"));
	}

	#[test]
	fn panel_and_account_routes_are_refused() {
		for (method, pattern) in [
			(Method::POST, "/api/v1/instances"),
			(Method::POST, "/api/v1/account/tokens"),
			(Method::GET, "/api/v1/account/tokens"),
			(Method::GET, "/api/v1/users"),
			(Method::GET, "/api/v1/tasks"),
			(Method::GET, "/api/v1/notifications"),
			(Method::GET, "/api/v1/activity"),
			(Method::POST, "/api/v1/imports"),
			(Method::POST, "/api/v1/java/install"),
			(Method::GET, "/api/v1/settings"),
			(Method::GET, "/api/v1/backups/deleted"),
		] {
			assert!(!allowed(&method, pattern), "{method} {pattern}");
		}
	}

	#[actix_web::test]
	async fn checks_the_full_pattern_of_scoped_routes() {
		use actix_web::{App, HttpResponse, test, web};

		async fn probe(req: HttpRequest) -> HttpResponse {
			HttpResponse::Ok().body(limited_token_allowed(&req).to_string())
		}
		let app = test::init_service(App::new().service(
			web::scope("/api/v1")
				.route("/instances/{id}/power", web::post().to(probe))
				.route("/account/tokens", web::get().to(probe)),
		))
		.await;
		for (uri, expected) in [("/api/v1/instances/3/power", "true"), ("/api/v1/account/tokens", "false")] {
			let method = if expected == "true" { Method::POST } else { Method::GET };
			let body = test::call_and_read_body(&app, test::TestRequest::default().method(method).uri(uri).to_request()).await;
			assert_eq!(body, expected, "{uri}");
		}
	}
}
