use serde_json::json;
use wiremock::matchers::{bearer_token, body_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;

const ZONE: &str = "zone123";
const RECORDS: &str = "/zones/zone123/dns_records";

fn client(server: &MockServer) -> Cloudflare {
	Cloudflare::new(&server.uri(), ZONE, "cf-token", 60, 1000).unwrap()
}

fn record(id: &str, kind: &str, name: &str, content: &str, comment: Option<&str>) -> serde_json::Value {
	json!({ "id": id, "type": kind, "name": name, "content": content, "ttl": 60, "proxied": false, "comment": comment })
}

#[tokio::test]
async fn lists_every_page_and_marks_managed_records() {
	let server = MockServer::start().await;
	Mock::given(method("GET"))
		.and(path(RECORDS))
		.and(bearer_token("cf-token"))
		.and(query_param("page", "1"))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({
			"success": true, "errors": [], "messages": [],
			"result": [record("a", "A", "Drew.Example.com", "203.0.113.10", Some(MANAGED_COMMENT)), record("b", "MX", "example.com", "mail.example.com", None)],
			"result_info": { "page": 1, "per_page": 500, "count": 2, "total_count": 3, "total_pages": 2 }
		})))
		.expect(1)
		.mount(&server)
		.await;
	Mock::given(method("GET"))
		.and(path(RECORDS))
		.and(query_param("page", "2"))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({
			"success": true, "errors": [], "messages": [],
			"result": [record("c", "TXT", "example.com", "\"v=spf1 -all\"", Some("hand-made"))],
			"result_info": { "page": 2, "per_page": 500, "count": 1, "total_count": 3, "total_pages": 2 }
		})))
		.expect(1)
		.mount(&server)
		.await;
	let zone = client(&server).list().await.unwrap();
	assert_eq!(zone.total, 3);
	assert_eq!(zone.records.len(), 3);
	assert_eq!(zone.records[0], DnsRecord { id: "a".into(), kind: RecordType::A, name: "drew.example.com".into(), content: "203.0.113.10".into(), managed: true });
	assert_eq!(zone.records[1].kind, RecordType::Other);
	assert!(!zone.records[2].managed);
}

#[tokio::test]
async fn creates_dns_only_records_with_the_marker() {
	let server = MockServer::start().await;
	Mock::given(method("POST"))
		.and(path(RECORDS))
		.and(body_json(json!({ "type": "A", "name": "*.drew.example.com", "content": "203.0.113.10", "ttl": 60, "proxied": false, "comment": MANAGED_COMMENT })))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({
			"success": true, "errors": [], "messages": [],
			"result": record("new", "A", "*.drew.example.com", "203.0.113.10", Some(MANAGED_COMMENT))
		})))
		.expect(1)
		.mount(&server)
		.await;
	let spec = RecordSpec { kind: RecordType::A, name: "*.drew.example.com".into(), content: "203.0.113.10".into() };
	let created = client(&server).create(&spec).await.unwrap();
	assert_eq!(created.id, "new");
	assert!(created.managed);
}

#[tokio::test]
async fn updates_in_place_and_treats_a_missing_record_as_deleted() {
	let server = MockServer::start().await;
	Mock::given(method("PUT"))
		.and(path(format!("{RECORDS}/rec1")))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({
			"success": true, "errors": [], "messages": [], "result": record("rec1", "AAAA", "drew.example.com", "2001:db8::1", Some(MANAGED_COMMENT))
		})))
		.mount(&server)
		.await;
	Mock::given(method("DELETE"))
		.and(path(format!("{RECORDS}/gone")))
		.respond_with(ResponseTemplate::new(404).set_body_json(json!({ "success": false, "errors": [{ "code": 81044, "message": "Record does not exist." }], "result": null })))
		.mount(&server)
		.await;
	let cloudflare = client(&server);
	let spec = RecordSpec { kind: RecordType::AAAA, name: "drew.example.com".into(), content: "2001:db8::1".into() };
	assert_eq!(cloudflare.update("rec1", &spec).await.unwrap().content, "2001:db8::1");
	cloudflare.delete("gone").await.unwrap();
}

#[tokio::test]
async fn reports_api_errors_without_retrying_them() {
	let server = MockServer::start().await;
	Mock::given(method("POST"))
		.and(path(RECORDS))
		.respond_with(ResponseTemplate::new(400).set_body_json(json!({ "success": false, "errors": [{ "code": 81053, "message": "An A record with that host already exists." }], "result": null })))
		.expect(1)
		.mount(&server)
		.await;
	let spec = RecordSpec { kind: RecordType::A, name: "drew.example.com".into(), content: "203.0.113.10".into() };
	let error = client(&server).create(&spec).await.unwrap_err();
	assert!(matches!(&error, DnsError::Api { status: 400, message } if message.contains("81053")), "{error}");
}

#[tokio::test]
async fn retries_rate_limits() {
	let server = MockServer::start().await;
	Mock::given(method("DELETE"))
		.and(path(format!("{RECORDS}/busy")))
		.respond_with(ResponseTemplate::new(429).set_body_json(json!({ "success": false, "errors": [{ "code": 10000, "message": "Rate limited" }] })))
		.up_to_n_times(2)
		.mount(&server)
		.await;
	Mock::given(method("DELETE"))
		.and(path(format!("{RECORDS}/busy")))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({ "success": true, "errors": [], "result": { "id": "busy" } })))
		.expect(1)
		.mount(&server)
		.await;
	client(&server).with_retry_delay(std::time::Duration::from_millis(10)).delete("busy").await.unwrap();
}

#[tokio::test]
async fn the_rate_limit_holds_requests_back() {
	let server = MockServer::start().await;
	Mock::given(method("DELETE"))
		.respond_with(ResponseTemplate::new(200).set_body_json(json!({ "success": true, "errors": [], "result": { "id": "x" } })))
		.mount(&server)
		.await;
	let slow = Cloudflare::new(&server.uri(), ZONE, "cf-token", 60, 300).unwrap();
	let started = std::time::Instant::now();
	for _ in 0..17 {
		slow.delete("x").await.unwrap();
	}
	assert!(started.elapsed() >= std::time::Duration::from_millis(900), "300 per 5 minutes allows a burst of 15, then one a second");
}
