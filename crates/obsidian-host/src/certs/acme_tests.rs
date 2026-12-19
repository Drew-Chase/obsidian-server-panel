//! Runs a whole DNS-01 order against a mock CA that checks the TXT records and signs the CSR.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use instant_acme::{BodyWrapper, RetryPolicy};
use obsidian_hosting_api::Domain;
use rcgen::{BasicConstraints, CertificateParams, CertificateSigningRequestParams, CertifiedIssuer, IsCa, KeyPair};
use serde_json::{Value, json};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

use super::*;
use crate::certs::{CertResolver, CertStore};
use crate::dns::fake::FakeDns;
use crate::dns::{DnsSync, RecordType};

const CHALLENGE: &str = "_acme-challenge.example.com";

#[derive(Default)]
struct CaState {
	thumbprint: Option<String>,
	ready: Vec<String>,
	certificate: Option<String>,
	dns_mismatch: Option<String>,
}

struct MockCa {
	base: String,
	dns: Arc<FakeDns>,
	issuer: CertifiedIssuer<'static, KeyPair>,
	state: Mutex<CaState>,
}

fn decode(part: &str) -> Value {
	serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap_or(Value::Null)
}

fn b64_sha256(text: &str) -> String {
	URL_SAFE_NO_PAD.encode(Sha256::digest(text.as_bytes()))
}

impl MockCa {
	fn json(&self, status: u16, body: Value) -> ResponseTemplate {
		ResponseTemplate::new(status).insert_header("Replay-Nonce", "nonce").insert_header("Content-Type", "application/json").set_body_json(body)
	}

	fn authz(&self, n: usize, wildcard: bool) -> Value {
		json!({
			"identifier": { "type": "dns", "value": "example.com" },
			"status": "pending",
			"wildcard": wildcard,
			"challenges": [
				{ "type": "http-01", "url": format!("{}/chall/http{n}", self.base), "token": format!("http{n}"), "status": "pending" },
				{ "type": "dns-01", "url": format!("{}/chall/{n}", self.base), "token": format!("token{n}"), "status": "pending" }
			]
		})
	}

	fn order(&self, state: &CaState) -> Value {
		let status = match (&state.certificate, state.ready.len()) {
			(Some(_), _) => "valid",
			(None, 2) => "ready",
			_ => "pending",
		};
		json!({
			"status": status,
			"identifiers": [{ "type": "dns", "value": "example.com" }, { "type": "dns", "value": "*.example.com" }],
			"authorizations": [format!("{}/authz/1", self.base), format!("{}/authz/2", self.base)],
			"finalize": format!("{}/finalize", self.base),
			"certificate": state.certificate.as_ref().map(|_| format!("{}/cert", self.base)),
		})
	}

	fn check_txt(&self, state: &mut CaState, token: &str) {
		let thumbprint = state.thumbprint.clone().unwrap_or_default();
		let expected = b64_sha256(&format!("{token}.{thumbprint}"));
		let present = self.dns.named(RecordType::TXT, CHALLENGE);
		if !present.contains(&expected) {
			state.dns_mismatch = Some(format!("expected {expected} in {present:?}"));
		}
	}

	fn sign(&self, payload: &Value) -> String {
		let csr = URL_SAFE_NO_PAD.decode(payload["csr"].as_str().unwrap()).unwrap();
		let params = CertificateSigningRequestParams::from_der(&csr.as_slice().into()).unwrap();
		let leaf = params.signed_by(&self.issuer).unwrap();
		format!("{}{}", leaf.pem(), AsRef::<rcgen::Certificate>::as_ref(&self.issuer).pem())
	}
}

impl Respond for MockCa {
	fn respond(&self, request: &Request) -> ResponseTemplate {
		let path = request.url.path().to_owned();
		if request.method.as_str() == "HEAD" || path == "/nonce" {
			return ResponseTemplate::new(200).insert_header("Replay-Nonce", "nonce");
		}
		if path == "/directory" {
			return self.json(200, json!({ "newNonce": format!("{}/nonce", self.base), "newAccount": format!("{}/account", self.base), "newOrder": format!("{}/order", self.base) }));
		}
		let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
		let protected = decode(body["protected"].as_str().unwrap_or_default());
		let payload = decode(body["payload"].as_str().unwrap_or_default());
		let mut state = self.state.lock().unwrap();
		match path.as_str() {
			"/account" => {
				let jwk = &protected["jwk"];
				let canonical = format!(r#"{{"crv":"{}","kty":"{}","x":"{}","y":"{}"}}"#, jwk["crv"].as_str().unwrap(), jwk["kty"].as_str().unwrap(), jwk["x"].as_str().unwrap(), jwk["y"].as_str().unwrap());
				state.thumbprint = Some(b64_sha256(&canonical));
				self.json(201, json!({ "status": "valid" })).insert_header("Location", format!("{}/acct/1", self.base))
			}
			"/order" => self.json(201, self.order(&state)).insert_header("Location", format!("{}/order/1", self.base)),
			"/order/1" => self.json(200, self.order(&state)),
			"/authz/1" => self.json(200, self.authz(1, false)),
			"/authz/2" => self.json(200, self.authz(2, true)),
			"/chall/1" | "/chall/2" => {
				let n = &path["/chall/".len()..];
				self.check_txt(&mut state, &format!("token{n}"));
				state.ready.push(n.to_owned());
				self.json(200, json!({ "type": "dns-01", "url": format!("{}{path}", self.base), "token": format!("token{n}"), "status": "processing" }))
			}
			"/finalize" => {
				state.certificate = Some(self.sign(&payload));
				self.json(200, self.order(&state))
			}
			"/cert" => ResponseTemplate::new(200).insert_header("Replay-Nonce", "nonce").insert_header("Content-Type", "application/pem-certificate-chain").set_body_string(state.certificate.clone().unwrap()),
			_ => ResponseTemplate::new(404),
		}
	}
}

#[tokio::test]
async fn issues_a_wildcard_certificate_through_dns_01() {
	let server = MockServer::start().await;
	let dns = Arc::new(FakeDns::default());
	dns.insert(RecordType::TXT, CHALLENGE, "left by a failed order", true);
	let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
	ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
	let issuer = CertifiedIssuer::self_signed(ca_params, KeyPair::generate().unwrap()).unwrap();
	let ca = Arc::new(MockCa { base: server.uri(), dns: dns.clone(), issuer, state: Mutex::new(CaState::default()) });
	Mock::given(any()).respond_with(ArcResponder(ca.clone())).mount(&server).await;

	let dir = tempfile::tempdir().unwrap();
	let http: HttpFactory = Arc::new(|| Box::new(Client::builder(TokioExecutor::new()).build_http::<BodyWrapper<bytes::Bytes>>()));
	let poll = RetryPolicy::new().initial_delay(Duration::from_millis(10)).timeout(Duration::from_secs(5));
	let client = AcmeClient::new(&format!("{}/directory", server.uri()), Some("ops@example.com"), dir.path().join("acme"), Duration::ZERO).with_http(http, poll);
	let domain = Domain::parse("example.com").unwrap();
	let sync = DnsSync::new(dns.clone(), domain.clone(), 200);
	let names = domain.certificate_names().to_vec();

	let (chain, key) = client.issue(&names, &sync).await.unwrap();
	{
		let state = ca.state.lock().unwrap();
		assert_eq!(state.dns_mismatch, None);
		assert_eq!(state.ready.len(), 2);
	}
	assert!(dns.named(RecordType::TXT, CHALLENGE).is_empty(), "challenge records are removed afterwards, stale ones too");
	assert_eq!(std::fs::read_dir(dir.path().join("acme")).unwrap().count(), 1, "the account is stored for renewals");

	let store = CertStore::new(dir.path().join("tls"), CertResolver::default());
	let info = store.install(&chain, &key).unwrap();
	assert!(info.covers(&names));
	assert!(store.resolver().current().is_some());

	{
		let mut state = ca.state.lock().unwrap();
		state.ready.clear();
		state.certificate = None;
	}
	client.issue(&names, &sync).await.unwrap();
	assert_eq!(ca.state.lock().unwrap().dns_mismatch, None, "a renewal signs with the stored account key");
}

/// Lets the test keep a handle on the CA's state while wiremock owns the responder.
struct ArcResponder(Arc<MockCa>);

impl Respond for ArcResponder {
	fn respond(&self, request: &Request) -> ResponseTemplate {
		self.0.respond(request)
	}
}
