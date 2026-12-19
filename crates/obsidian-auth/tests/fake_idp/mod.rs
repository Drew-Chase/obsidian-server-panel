use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use actix_web::http::header::AUTHORIZATION;
use actix_web::{App, HttpRequest, HttpResponse, HttpServer, web};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use obsidian_auth::generate_token;
use openidconnect::url::Url;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::Generate;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const CLIENT_ID: &str = "panel";
pub const CLIENT_SECRET: &str = "client-secret";
const KEY_ID: &str = "test-key";

struct Grant {
	claims: Value,
	userinfo: Value,
	challenge: String,
	redirect_uri: String,
}

#[derive(Default)]
struct Store {
	codes: HashMap<String, Grant>,
	access: HashMap<String, Value>,
}

#[derive(Clone)]
struct Provider {
	issuer: String,
	key: Arc<SigningKey>,
	store: Arc<Mutex<Store>>,
}

/// A minimal OpenID Connect provider: discovery, ES256-signed ID tokens, PKCE-checked code exchange and userinfo.
pub struct FakeIdp {
	pub issuer: String,
	provider: Provider,
}

impl FakeIdp {
	pub async fn start() -> Self {
		let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
		let issuer = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
		let provider = Provider {
			issuer: issuer.clone(),
			key: Arc::new(SigningKey::generate_from_rng(&mut rand::rng())),
			store: Arc::default(),
		};
		let shared = provider.clone();
		let server = HttpServer::new(move || {
			App::new()
				.app_data(web::Data::new(shared.clone()))
				.route("/.well-known/openid-configuration", web::get().to(discovery))
				.route("/jwks", web::get().to(jwks))
				.route("/token", web::post().to(token))
				.route("/userinfo", web::get().to(userinfo))
		})
		.workers(1)
		.listen(listener)
		.unwrap();
		actix_web::rt::spawn(server.run());
		Self { issuer, provider }
	}

	/// The user signs in at the provider as `claims` and is sent back. Returns the `state` and `code` the callback gets.
	/// A `nonce` in `claims` replaces the one the panel asked for; `userinfo` is served from the userinfo endpoint instead.
	pub fn approve(&self, authorize_url: &str, mut claims: Value, userinfo: Value) -> (String, String) {
		let url = Url::parse(authorize_url).unwrap();
		let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
		assert!(authorize_url.starts_with(&format!("{}/authorize?", self.issuer)), "{authorize_url}");
		assert_eq!(query["client_id"], CLIENT_ID);
		assert_eq!(query["response_type"], "code");
		assert_eq!(query["code_challenge_method"], "S256");
		assert!(query["scope"].split(' ').any(|scope| scope == "openid"));
		let now = chrono::Utc::now().timestamp();
		let object = claims.as_object_mut().unwrap();
		object.entry("nonce").or_insert_with(|| json!(query["nonce"]));
		object.insert("iss".into(), json!(self.issuer));
		object.insert("aud".into(), json!(CLIENT_ID));
		object.insert("iat".into(), json!(now));
		object.insert("exp".into(), json!(now + 300));
		let code = generate_token();
		let grant = Grant {
			claims,
			userinfo,
			challenge: query["code_challenge"].clone(),
			redirect_uri: query["redirect_uri"].clone(),
		};
		self.provider.store.lock().unwrap().codes.insert(code.clone(), grant);
		(query["state"].clone(), code)
	}
}

fn b64(bytes: &[u8]) -> String {
	URL_SAFE_NO_PAD.encode(bytes)
}

async fn discovery(provider: web::Data<Provider>) -> HttpResponse {
	let issuer = &provider.issuer;
	HttpResponse::Ok().json(json!({
		"issuer": issuer,
		"authorization_endpoint": format!("{issuer}/authorize"),
		"token_endpoint": format!("{issuer}/token"),
		"userinfo_endpoint": format!("{issuer}/userinfo"),
		"jwks_uri": format!("{issuer}/jwks"),
		"response_types_supported": ["code"],
		"subject_types_supported": ["public"],
		"id_token_signing_alg_values_supported": ["ES256"],
		"scopes_supported": ["openid", "email", "profile"],
	}))
}

async fn jwks(provider: web::Data<Provider>) -> HttpResponse {
	let point = provider.key.verifying_key().to_sec1_point(false);
	let bytes = point.as_bytes();
	HttpResponse::Ok().json(json!({ "keys": [{
		"kty": "EC", "crv": "P-256", "use": "sig", "alg": "ES256", "kid": KEY_ID,
		"x": b64(&bytes[1..33]), "y": b64(&bytes[33..65]),
	}]}))
}

fn sign(key: &SigningKey, claims: &Value) -> String {
	let header = json!({ "alg": "ES256", "typ": "JWT", "kid": KEY_ID });
	let input = format!("{}.{}", b64(header.to_string().as_bytes()), b64(claims.to_string().as_bytes()));
	let signature: Signature = key.sign(input.as_bytes());
	format!("{input}.{}", b64(&signature.to_bytes()))
}

fn client_authenticated(req: &HttpRequest) -> bool {
	let expected = format!("Basic {}", STANDARD.encode(format!("{CLIENT_ID}:{CLIENT_SECRET}")));
	req.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok()) == Some(expected.as_str())
}

async fn token(provider: web::Data<Provider>, req: HttpRequest, form: web::Form<HashMap<String, String>>) -> HttpResponse {
	let refused = |error: &str| HttpResponse::BadRequest().json(json!({ "error": error }));
	if !client_authenticated(&req) {
		return HttpResponse::Unauthorized().json(json!({ "error": "invalid_client" }));
	}
	let mut store = provider.store.lock().unwrap();
	let Some(grant) = form.get("code").and_then(|code| store.codes.remove(code)) else {
		return refused("invalid_grant");
	};
	let verifier = form.get("code_verifier").cloned().unwrap_or_default();
	if b64(&Sha256::digest(verifier.as_bytes())) != grant.challenge {
		return refused("invalid_grant");
	}
	if form.get("redirect_uri") != Some(&grant.redirect_uri) || form.get("grant_type").map(String::as_str) != Some("authorization_code") {
		return refused("invalid_request");
	}
	let access_token = generate_token();
	let mut userinfo = grant.userinfo;
	userinfo.as_object_mut().unwrap().insert("sub".into(), grant.claims["sub"].clone());
	store.access.insert(access_token.clone(), userinfo);
	HttpResponse::Ok().json(json!({
		"access_token": access_token,
		"token_type": "Bearer",
		"expires_in": 300,
		"id_token": sign(&provider.key, &grant.claims),
	}))
}

async fn userinfo(provider: web::Data<Provider>, req: HttpRequest) -> HttpResponse {
	let token = req
		.headers()
		.get(AUTHORIZATION)
		.and_then(|value| value.to_str().ok())
		.and_then(|value| value.strip_prefix("Bearer "))
		.unwrap_or_default();
	match provider.store.lock().unwrap().access.get(token) {
		Some(claims) => HttpResponse::Ok().json(claims),
		None => HttpResponse::Unauthorized().finish(),
	}
}
