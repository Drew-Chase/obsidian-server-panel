use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use obsidian_auth::{AuthService, ClientInfo, RelyingParty, SecretBox, generate_token};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::Generate;
use serde_cbor_2::Value;
use serde_json::{Value as Json, json};
use sha2::{Digest, Sha256};

const ORIGIN: &str = "https://panel.example.com";
const FLAG_UP: u8 = 0x01;
const FLAG_UV: u8 = 0x04;
const FLAG_AT: u8 = 0x40;

async fn service() -> (tempfile::TempDir, AuthService) {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let secrets = SecretBox::load_or_create(paths.data_dir()).unwrap();
	(dir, AuthService::new(db, EventBus::new(), secrets))
}

fn client(ip: &str) -> ClientInfo {
	ClientInfo { ip: ip.to_owned(), user_agent: Some("test".to_owned()) }
}

fn b64(bytes: &[u8]) -> String {
	URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64(value: &Json) -> Vec<u8> {
	URL_SAFE_NO_PAD.decode(value.as_str().expect("base64url string")).expect("valid base64url")
}

/// A software authenticator that answers prompts the way a browser hands them to the page.
struct Authenticator {
	key: SigningKey,
	credential_id: Vec<u8>,
	user_handle: Vec<u8>,
	counter: u32,
}

impl Authenticator {
	fn new() -> Self {
		Self {
			key: SigningKey::generate_from_rng(&mut rand::rng()),
			credential_id: rand::random::<[u8; 16]>().to_vec(),
			user_handle: Vec::new(),
			counter: 0,
		}
	}

	fn client_data(kind: &str, challenge: &Json) -> Vec<u8> {
		json!({ "type": kind, "challenge": challenge, "origin": ORIGIN, "crossOrigin": false }).to_string().into_bytes()
	}

	fn auth_data(&self, flags: u8, attested: Option<Vec<u8>>) -> Vec<u8> {
		let mut data = Sha256::digest(b"panel.example.com").to_vec();
		data.push(flags);
		data.extend_from_slice(&self.counter.to_be_bytes());
		data.extend(attested.unwrap_or_default());
		data
	}

	fn cose_key(&self) -> Vec<u8> {
		let point = self.key.verifying_key().to_sec1_point(false);
		let bytes = point.as_bytes();
		let key = BTreeMap::from([
			(Value::Integer(1), Value::Integer(2)),
			(Value::Integer(3), Value::Integer(-7)),
			(Value::Integer(-1), Value::Integer(1)),
			(Value::Integer(-2), Value::Bytes(bytes[1..33].to_vec())),
			(Value::Integer(-3), Value::Bytes(bytes[33..65].to_vec())),
		]);
		serde_cbor_2::to_vec(&Value::Map(key)).unwrap()
	}

	fn register(&mut self, options: &Json, resident: bool) -> Json {
		let options = &options["publicKey"];
		self.user_handle = unb64(&options["user"]["id"]);
		let mut attested = vec![0u8; 16];
		attested.extend_from_slice(&(self.credential_id.len() as u16).to_be_bytes());
		attested.extend_from_slice(&self.credential_id);
		attested.extend(self.cose_key());
		let auth_data = self.auth_data(FLAG_UP | FLAG_UV | FLAG_AT, Some(attested));
		let object = BTreeMap::from([
			(Value::Text("fmt".into()), Value::Text("none".into())),
			(Value::Text("attStmt".into()), Value::Map(BTreeMap::new())),
			(Value::Text("authData".into()), Value::Bytes(auth_data)),
		]);
		json!({
			"id": b64(&self.credential_id),
			"rawId": b64(&self.credential_id),
			"type": "public-key",
			"response": {
				"attestationObject": b64(&serde_cbor_2::to_vec(&Value::Map(object)).unwrap()),
				"clientDataJSON": b64(&Self::client_data("webauthn.create", &options["challenge"])),
				"transports": ["internal"],
			},
			"clientExtensionResults": { "credProps": { "rk": resident } },
		})
	}

	fn sign_in(&mut self, options: &Json) -> Json {
		self.counter += 1;
		let client_data = Self::client_data("webauthn.get", &options["publicKey"]["challenge"]);
		let auth_data = self.auth_data(FLAG_UP | FLAG_UV, None);
		let mut signed = auth_data.clone();
		signed.extend_from_slice(&Sha256::digest(&client_data));
		let signature: Signature = self.key.sign(&signed);
		json!({
			"id": b64(&self.credential_id),
			"rawId": b64(&self.credential_id),
			"type": "public-key",
			"response": {
				"authenticatorData": b64(&auth_data),
				"clientDataJSON": b64(&client_data),
				"signature": b64(signature.to_der().as_bytes()),
				"userHandle": b64(&self.user_handle),
			},
			"clientExtensionResults": {},
		})
	}
}

async fn register(auth: &AuthService, rp: &RelyingParty, user_id: i64, device: &mut Authenticator) -> obsidian_auth::PasskeyInfo {
	let user = auth.user(user_id).await.unwrap().unwrap();
	let (ceremony, options) = auth.begin_passkey_registration(rp, &user).await.unwrap();
	let options = serde_json::to_value(&options).unwrap();
	assert_eq!(options["publicKey"]["authenticatorSelection"]["residentKey"], "required");
	let answer = serde_json::from_value(device.register(&options, true)).unwrap();
	auth.finish_passkey_registration(rp, user_id, &ceremony, " Laptop ", &answer).await.unwrap()
}

async fn sign_in(auth: &AuthService, rp: &RelyingParty, device: &mut Authenticator, ip: &str) -> obsidian_common::Result<(String, obsidian_auth::UserProfile)> {
	let (ceremony, options) = auth.begin_passkey_sign_in(rp).await.unwrap();
	let options = serde_json::to_value(&options).unwrap();
	assert!(options.get("mediation").is_none(), "the prompt is a modal one, not autofill");
	let answer = serde_json::from_value(device.sign_in(&options)).unwrap();
	auth.finish_passkey_sign_in(rp, &ceremony, &answer, &client(ip)).await
}

#[tokio::test]
async fn a_registered_passkey_signs_in_from_a_new_address() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, &generate_token()).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;
	let rp = RelyingParty::from_public_url(ORIGIN).unwrap();
	let mut device = Authenticator::new();

	let info = register(&auth, &rp, user, &mut device).await;
	assert_eq!(info.name, "Laptop");
	assert_eq!(info.rp_id, "panel.example.com");
	assert!(info.last_used_at.is_none());
	let me = auth.user(user).await.unwrap().unwrap();
	let (_, again) = auth.begin_passkey_registration(&rp, &me).await.unwrap();
	let again = serde_json::to_value(&again).unwrap();
	assert_eq!(
		again["publicKey"]["excludeCredentials"][0]["id"],
		b64(&device.credential_id),
		"the browser is told which authenticators already hold a passkey"
	);

	let (session, profile) = sign_in(&auth, &rp, &mut device, "198.51.100.4").await.unwrap();
	assert_eq!(profile.id, user);
	assert_eq!(auth.user_for_session(&session).await.unwrap().unwrap().id, user);
	assert!(auth.list_passkeys(user).await.unwrap()[0].last_used_at.is_some());
	let trusted = auth.list_trusted_ips(user).await.unwrap();
	assert!(trusted.iter().any(|ip| ip.ip == "198.51.100.4"), "a passkey proves the user, so the address is trusted");

	sign_in(&auth, &rp, &mut device, "198.51.100.4").await.unwrap();
	device.counter = 1;
	assert!(
		matches!(sign_in(&auth, &rp, &mut device, "198.51.100.4").await, Err(CommonError::Unauthorized(_))),
		"a counter that went backwards means a cloned authenticator"
	);
}

#[tokio::test]
async fn ceremonies_are_single_use_and_bound_to_their_user() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, &generate_token()).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;
	let rp = RelyingParty::from_public_url(ORIGIN).unwrap();
	let mut device = Authenticator::new();

	let me = auth.user(user).await.unwrap().unwrap();
	let (ceremony, options) = auth.begin_passkey_registration(&rp, &me).await.unwrap();
	let options = serde_json::to_value(&options).unwrap();
	let answer = serde_json::from_value(device.register(&options, true)).unwrap();
	assert!(matches!(
		auth.finish_passkey_registration(&rp, user + 1, &ceremony, "", &answer).await,
		Err(CommonError::Invalid(_))
	));
	assert!(
		matches!(auth.finish_passkey_registration(&rp, user, &ceremony, "", &answer).await, Err(CommonError::Invalid(_))),
		"a refused answer used up the prompt"
	);

	let (ceremony, options) = auth.begin_passkey_registration(&rp, &me).await.unwrap();
	let options = serde_json::to_value(&options).unwrap();
	let not_resident = serde_json::from_value(device.register(&options, false)).unwrap();
	assert!(matches!(
		auth.finish_passkey_registration(&rp, user, &ceremony, "", &not_resident).await,
		Err(CommonError::Invalid(_))
	));

	register(&auth, &rp, user, &mut device).await;
	let (ceremony, options) = auth.begin_passkey_sign_in(&rp).await.unwrap();
	let answer = serde_json::from_value(device.sign_in(&serde_json::to_value(&options).unwrap())).unwrap();
	auth.finish_passkey_sign_in(&rp, &ceremony, &answer, &client("10.0.0.1")).await.unwrap();
	assert!(matches!(
		auth.finish_passkey_sign_in(&rp, &ceremony, &answer, &client("10.0.0.1")).await,
		Err(CommonError::Unauthorized(_))
	));
}

#[tokio::test]
async fn unknown_moved_or_removed_passkeys_are_refused() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, "correct horse battery").await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;
	let rp = RelyingParty::from_public_url(ORIGIN).unwrap();
	let mut device = Authenticator::new();

	let mut stranger = Authenticator::new();
	stranger.user_handle = rand::random::<[u8; 16]>().to_vec();
	assert!(matches!(sign_in(&auth, &rp, &mut stranger, "10.0.0.1").await, Err(CommonError::Unauthorized(_))));

	let info = register(&auth, &rp, user, &mut device).await;
	let moved = RelyingParty::from_public_url("https://other.example.com").unwrap();
	assert!(matches!(sign_in(&auth, &moved, &mut device, "10.0.0.1").await, Err(CommonError::Unauthorized(_))));

	auth.delete_passkey(user, info.id).await.unwrap();
	assert!(matches!(auth.delete_passkey(user, info.id).await, Err(CommonError::NotFound(_))));
	assert!(matches!(sign_in(&auth, &rp, &mut device, "10.0.0.1").await, Err(CommonError::Unauthorized(_))));

	register(&auth, &rp, user, &mut device).await;
	auth.reset_password("root", "another long password").await.unwrap();
	assert!(auth.list_passkeys(user).await.unwrap().is_empty(), "a password reset keeps no other way in");
	let kinds: Vec<String> = auth.security_events(user).await.unwrap().into_iter().map(|event| event.kind).collect();
	assert!(kinds.iter().any(|kind| kind == "passkey_added"));
	assert!(kinds.iter().any(|kind| kind == "passkey_removed"));
}
