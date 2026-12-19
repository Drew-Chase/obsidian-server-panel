use std::net::SocketAddr;

use actix_web::http::StatusCode;
use actix_web::http::header::AUTHORIZATION;
use actix_web::test::{TestRequest, call_service, init_service, read_body_json};
use actix_web::{App, web};
use obsidian_hosting_api::{AccountInfo, RouteState, RouteStatusReport, env, paths};
use serde_json::{Value, json};

use super::*;
use crate::testing::{SERVICE_TOKEN, harness};

const PANEL_PEER: &str = "172.30.0.2:40000";

macro_rules! billing_app {
	($host:expr) => {
		init_service(
			App::new()
				.app_data(web::Data::from($host.clone()))
				.app_data(web::Data::new(ServiceToken::new(SERVICE_TOKEN)))
				.configure(configure_billing),
		)
		.await
	};
}

macro_rules! panel_app {
	($host:expr) => {
		init_service(App::new().app_data(web::Data::from($host.clone())).configure(configure_panel)).await
	};
}

fn bearer(token: &str) -> (actix_web::http::header::HeaderName, String) {
	(AUTHORIZATION, format!("Bearer {token}"))
}

fn create_body(slug: &str) -> Value {
	json!({ "slug": slug, "tier": "starter", "admin": { "username": "owner", "email": "owner@example.org", "password": "correct horse" } })
}

fn panel_request(token: &str) -> TestRequest {
	TestRequest::default().insert_header(bearer(token)).peer_addr(PANEL_PEER.parse::<SocketAddr>().unwrap())
}

#[actix_web::test]
async fn billing_needs_the_service_token() {
	let h = harness().await;
	let app = billing_app!(h.host);
	let health = call_service(&app, TestRequest::get().uri(paths::HEALTH).to_request()).await;
	assert_eq!(health.status(), StatusCode::OK);
	for header in [None, Some("Bearer wrong"), Some("Basic Zm9vOmJhcg=="), Some(SERVICE_TOKEN)] {
		let mut request = TestRequest::get().uri(paths::billing::TIERS);
		if let Some(value) = header {
			request = request.insert_header((AUTHORIZATION, value));
		}
		let response = call_service(&app, request.to_request()).await;
		assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{header:?}");
		let body: Value = read_body_json(response).await;
		assert_eq!(body["code"], "unauthorized");
	}
	let response = call_service(&app, TestRequest::get().uri(paths::billing::TIERS).insert_header(bearer(SERVICE_TOKEN)).to_request()).await;
	assert_eq!(response.status(), StatusCode::OK);
	let tiers: Value = read_body_json(response).await;
	assert_eq!(tiers.as_array().unwrap().len(), 4);
	assert_eq!(tiers[0]["published_ports"], 2);
}

#[actix_web::test]
async fn billing_runs_the_account_lifecycle() {
	let h = harness().await;
	let app = billing_app!(h.host);
	let create = || TestRequest::post().uri(paths::billing::ACCOUNTS).insert_header(bearer(SERVICE_TOKEN)).set_json(create_body("drew")).to_request();
	let created = call_service(&app, create()).await;
	assert_eq!(created.status(), StatusCode::CREATED);
	let view: Value = read_body_json(created).await;
	assert_eq!(view["slug"], "drew");
	assert_eq!(view["state"], "active");
	assert_eq!(view["container"], "acct-drew");
	assert_eq!(call_service(&app, create()).await.status(), StatusCode::OK, "repeating a create is harmless");

	let account_path = paths::for_account(paths::billing::ACCOUNT, &"drew".parse().unwrap());
	let tier = call_service(
		&app,
		TestRequest::put().uri(&format!("{account_path}/tier")).insert_header(bearer(SERVICE_TOKEN)).set_json(json!({ "tier": "standard" })).to_request(),
	)
	.await;
	assert_eq!(tier.status(), StatusCode::OK);
	let change: Value = read_body_json(tier).await;
	assert_eq!(change["restarted"], true);
	assert_eq!(change["account"]["tier"], "standard");

	let suspended = call_service(&app, TestRequest::post().uri(&format!("{account_path}/suspend")).insert_header(bearer(SERVICE_TOKEN)).to_request()).await;
	let suspended: Value = read_body_json(suspended).await;
	assert_eq!(suspended["state"], "suspended");

	let ports = call_service(&app, TestRequest::get().uri(paths::billing::PORTS).insert_header(bearer(SERVICE_TOKEN)).to_request()).await;
	let ports: Value = read_body_json(ports).await;
	assert_eq!(ports["pool"], "30000-30019");
	assert_eq!(ports["used"], 5);
	assert_eq!(ports["free"], 15);
	assert_eq!(ports["accounts"][0]["account"], "drew");

	let renamed = call_service(
		&app,
		TestRequest::post().uri(&format!("{account_path}/rename")).insert_header(bearer(SERVICE_TOKEN)).set_json(json!({ "slug": "andrew" })).to_request(),
	)
	.await;
	assert_eq!(renamed.status(), StatusCode::OK);
	let held = call_service(&app, TestRequest::post().uri(paths::billing::ACCOUNTS).insert_header(bearer(SERVICE_TOKEN)).set_json(create_body("drew")).to_request()).await;
	assert_eq!(held.status(), StatusCode::CONFLICT);
	let held: Value = read_body_json(held).await;
	assert_eq!(held["code"], "slug_held");

	let delete = |path: String| TestRequest::delete().uri(&path).insert_header(bearer(SERVICE_TOKEN)).to_request();
	assert_eq!(call_service(&app, delete("/api/v1/accounts/andrew?remove_volume=true".to_owned())).await.status(), StatusCode::NO_CONTENT);
	assert_eq!(call_service(&app, delete("/api/v1/accounts/andrew".to_owned())).await.status(), StatusCode::NO_CONTENT);
	let missing = call_service(&app, TestRequest::get().uri("/api/v1/accounts/andrew").insert_header(bearer(SERVICE_TOKEN)).to_request()).await;
	assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[actix_web::test]
async fn billing_refuses_bad_requests_with_reasons() {
	let h = harness().await;
	let app = billing_app!(h.host);
	let post = |body: Value| TestRequest::post().uri(paths::billing::ACCOUNTS).insert_header(bearer(SERVICE_TOKEN)).set_json(body).to_request();
	let reserved = call_service(&app, post(create_body("admin"))).await;
	assert_eq!(reserved.status(), StatusCode::UNPROCESSABLE_ENTITY);
	let malformed = call_service(&app, post(json!({ "slug": "Bad Name", "tier": "starter" }))).await;
	assert_eq!(malformed.status(), StatusCode::UNPROCESSABLE_ENTITY);
	let mut unknown = create_body("drew");
	unknown["tier"] = json!("gold");
	let unknown = call_service(&app, post(unknown)).await;
	let body: Value = read_body_json(unknown).await;
	assert_eq!(body["code"], "unknown_tier");
}

#[actix_web::test]
async fn panels_are_scoped_to_their_own_account() {
	let h = harness().await;
	h.host.create_account(&crate::testing::spec("drew", "starter")).await.unwrap();
	h.host.create_account(&crate::testing::spec("sam", "starter")).await.unwrap();
	let drew_token = h.runtime.container("acct-drew").unwrap().spec.secret_env[env::HOST_AGENT_TOKEN].clone();
	let app = panel_app!(h.host);

	let account = call_service(&app, panel_request(&drew_token).uri(paths::panel::ACCOUNT).to_request()).await;
	assert_eq!(account.status(), StatusCode::OK);
	let info: AccountInfo = read_body_json(account).await;
	assert_eq!(info.account.as_str(), "drew");
	assert_eq!(info.domain.as_str(), "example.com");
	assert_eq!(info.published_ports.len(), 3);

	let push = json!({ "routes": [{ "slug": "survival", "internal_port": 25570, "proxy_protocol": true }, { "slug": "creative", "internal_port": 25571, "sleeping": true }] });
	let pushed = call_service(&app, panel_request(&drew_token).method(actix_web::http::Method::PUT).uri(paths::panel::ROUTES).set_json(push).to_request()).await;
	assert_eq!(pushed.status(), StatusCode::OK);
	let report: RouteStatusReport = read_body_json(pushed).await;
	assert_eq!(report.state_of("survival"), RouteState::Routed);
	assert_eq!(report.state_of("creative"), RouteState::Asleep);
	let table = h.host.routes.load();
	assert!(table.java("survival.drew.example.com").unwrap().proxy_protocol);
	assert!(table.java("survival.sam.example.com").is_none(), "a panel can only route its own names");

	let status = call_service(&app, panel_request(&drew_token).uri(paths::panel::ROUTE_STATUS).to_request()).await;
	let status: RouteStatusReport = read_body_json(status).await;
	assert_eq!(status.routes.len(), 2);

	let duplicate = json!({ "routes": [{ "slug": "a", "internal_port": 1 }, { "slug": "b", "aliases": ["a"], "internal_port": 2 }] });
	let refused = call_service(&app, panel_request(&drew_token).method(actix_web::http::Method::PUT).uri(paths::panel::ROUTES).set_json(duplicate).to_request()).await;
	assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
	assert!(h.host.routes.load().java("survival.drew.example.com").is_some(), "a refused push keeps the previous set");

	for token in ["", "not-a-token", SERVICE_TOKEN] {
		let response = call_service(&app, panel_request(token).uri(paths::panel::ACCOUNT).to_request()).await;
		assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{token}");
	}
	let billing_route = call_service(&app, panel_request(&drew_token).uri(paths::billing::TIERS).to_request()).await;
	assert_eq!(billing_route.status(), StatusCode::NOT_FOUND, "the panel listener serves no billing routes");
}

#[test]
fn the_document_lists_every_contract_path() {
	let doc = serde_json::to_value(document()).unwrap();
	let documented: Vec<&str> = doc["paths"].as_object().unwrap().keys().map(String::as_str).collect();
	for path in [
		paths::HEALTH,
		paths::panel::ROUTES,
		paths::panel::ROUTE_STATUS,
		paths::panel::ACCOUNT,
		paths::billing::ACCOUNTS,
		paths::billing::ACCOUNT,
		paths::billing::ACCOUNT_TIER,
		paths::billing::ACCOUNT_SUSPEND,
		paths::billing::ACCOUNT_RESUME,
		paths::billing::ACCOUNT_RENAME,
		paths::billing::TIERS,
		paths::billing::PORTS,
	] {
		assert!(documented.contains(&path), "{path} is not documented");
	}
	assert_eq!(documented.len(), 12);
	assert!(doc["components"]["securitySchemes"]["bearer"].is_object());
}
