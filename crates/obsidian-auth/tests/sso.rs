mod fake_idp;

use fake_idp::{CLIENT_ID, CLIENT_SECRET, FakeIdp};
use obsidian_auth::{
	AccountCreation, AccountMatching, AccountSpec, AuthService, ClientInfo, NewUser, OidcConfig, Provisioned, SecretBox,
	SsoError, SsoFailure, SsoIntent, SsoOutcome,
};
use obsidian_common::{CommonError, EventBus, Paths, UserId};
use obsidian_db::Db;
use serde_json::{Value, json};

const CALLBACK: &str = "https://panel.example.com/api/v1/auth/oidc/callback";

struct Fixture {
	_dir: tempfile::TempDir,
	auth: AuthService,
	idp: FakeIdp,
	admin: UserId,
}

async fn fixture(matching: AccountMatching, account_creation: AccountCreation) -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db, EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let admin = NewUser {
		username: "admin".into(),
		email: Some("admin@example.com".into()),
		password: "admin-password".into(),
		is_admin: true,
		instance_limit: None,
	};
	let admin = auth.create_first_admin(&admin).await.unwrap().id;
	let idp = FakeIdp::start().await;
	let config = OidcConfig {
		enabled: true,
		name: "Example ID".into(),
		issuer: idp.issuer.clone(),
		client_id: CLIENT_ID.into(),
		client_secret: Some(CLIENT_SECRET.into()),
		scopes: String::new(),
		account_creation,
		matching,
	};
	auth.save_oidc(config).await.unwrap();
	Fixture { _dir: dir, auth, idp, admin }
}

fn client() -> ClientInfo {
	ClientInfo { ip: "203.0.113.9".into(), user_agent: Some("test".into()) }
}

fn sign_in() -> SsoIntent {
	SsoIntent::SignIn { next: "/instances".into() }
}

impl Fixture {
	async fn add_user(&self, username: &str, email: &str) -> UserId {
		let user = NewUser {
			username: username.into(),
			email: Some(email.into()),
			password: "user-password".into(),
			is_admin: false,
			instance_limit: None,
		};
		self.auth.create_user(self.admin, &user).await.unwrap().id
	}

	async fn attempt(&self, intent: SsoIntent, claims: Value, userinfo: Value) -> Result<SsoOutcome, SsoError> {
		let start = self.auth.begin_sso(CALLBACK, intent).await.unwrap();
		let (state, code) = self.idp.approve(&start.url, claims, userinfo);
		self.auth.finish_sso(&state, &code, Some(&start.binding), &client()).await
	}

	async fn signed_in(&self, claims: Value) -> obsidian_auth::UserProfile {
		match self.attempt(sign_in(), claims, json!({})).await {
			Ok(SsoOutcome::SignedIn { user, next, session_token }) => {
				assert_eq!(next, "/instances");
				assert_eq!(self.auth.user_for_session(&session_token).await.unwrap().map(|u| u.id), Some(user.id));
				*user
			}
			other => panic!("expected a sign-in, got {other:?}"),
		}
	}

	async fn refused(&self, claims: Value) -> SsoFailure {
		match self.attempt(sign_in(), claims, json!({})).await {
			Err(error) => {
				assert!(!error.linking);
				error.failure
			}
			Ok(outcome) => panic!("expected a refusal, got {outcome:?}"),
		}
	}
}

#[actix_web::test]
async fn verified_email_matches_and_the_subject_sticks() {
	let f = fixture(AccountMatching::Email, AccountCreation::ExistingOnly).await;
	let alice = f.add_user("alice", "alice@example.com").await;
	let unverified = json!({ "sub": "alice-sub", "email": "Alice@Example.com", "email_verified": false });
	assert_eq!(f.refused(unverified).await, SsoFailure::NoAccount);
	let user = f.signed_in(json!({ "sub": "alice-sub", "email": "Alice@Example.com", "email_verified": true })).await;
	assert_eq!(user.id, alice);
	let renamed = f.signed_in(json!({ "sub": "alice-sub", "email": "alice@new.example", "email_verified": true })).await;
	assert_eq!(renamed.id, alice);
	let identities = f.auth.sso_identities(alice).await.unwrap();
	assert_eq!(identities.len(), 1);
	assert_eq!(identities[0].issuer, f.idp.issuer);
	assert_eq!(identities[0].email.as_deref(), Some("alice@new.example"));
	assert_eq!(f.refused(json!({ "sub": "someone-else", "email": "bob@example.com", "email_verified": true })).await, SsoFailure::NoAccount);
}

#[actix_web::test]
async fn administrators_are_never_matched_automatically() {
	let f = fixture(AccountMatching::Email, AccountCreation::Automatic).await;
	let claims = json!({ "sub": "admin-sub", "email": "admin@example.com", "email_verified": true });
	assert_eq!(f.refused(claims.clone()).await, SsoFailure::AdminAccount);
	assert!(f.auth.sso_identities(f.admin).await.unwrap().is_empty());
	match f.attempt(SsoIntent::Link { user_id: f.admin }, claims.clone(), json!({})).await {
		Ok(SsoOutcome::Linked { user_id }) => assert_eq!(user_id, f.admin),
		other => panic!("expected a link, got {other:?}"),
	}
	assert_eq!(f.signed_in(claims).await.id, f.admin);
	let again = f.auth.begin_sso(CALLBACK, SsoIntent::Link { user_id: f.admin }).await;
	assert!(matches!(again, Err(CommonError::Conflict(_))));
}

#[actix_web::test]
async fn automatic_accounts_start_without_a_password() {
	let f = fixture(AccountMatching::None, AccountCreation::Automatic).await;
	f.add_user("jane", "jane@other.example").await;
	let claims = json!({ "sub": "jane-sub", "preferred_username": "Jane", "email": "jane@example.com", "email_verified": true });
	let user = f.signed_in(claims.clone()).await;
	assert_eq!(user.username, "jane2");
	assert_eq!(user.email.as_deref(), Some("jane@example.com"));
	assert!(user.email_verified);
	assert!(!user.has_password);
	assert!(!user.is_admin);
	assert_eq!(f.signed_in(claims).await.id, user.id);
	let identity = f.auth.sso_identities(user.id).await.unwrap()[0].id;
	assert!(matches!(f.auth.unlink_sso(user.id, identity).await, Err(CommonError::Conflict(_))));
	f.auth.change_password(user.id, "", "first-password", None, false, &client()).await.unwrap();
	assert!(f.auth.profile(user.id).await.unwrap().has_password);
	assert_eq!(f.auth.sso_identities(user.id).await.unwrap().len(), 1);
	f.auth.unlink_sso(user.id, identity).await.unwrap();
	assert!(f.auth.sso_identities(user.id).await.unwrap().is_empty());
}

#[actix_web::test]
async fn missing_claims_come_from_userinfo() {
	let f = fixture(AccountMatching::Username, AccountCreation::ExistingOnly).await;
	let carol = f.add_user("carol", "carol@example.com").await;
	let result = f.attempt(sign_in(), json!({ "sub": "carol-sub" }), json!({ "preferred_username": "Carol" })).await;
	assert!(matches!(result, Ok(SsoOutcome::SignedIn { ref user, .. }) if user.id == carol), "{result:?}");
}

#[actix_web::test]
async fn provisioned_accounts_match_by_external_id() {
	let f = fixture(AccountMatching::ExternalId, AccountCreation::ExistingOnly).await;
	let spec = AccountSpec { username: "customer".into(), email: None, password: None, instance_limit: None };
	let Provisioned::Created(customer) = f.auth.provision_account("client-42", &spec, "billing").await.unwrap() else {
		panic!("expected a new account");
	};
	assert!(!customer.has_password);
	assert_eq!(f.signed_in(json!({ "sub": "client-42" })).await.id, customer.id);
	f.auth.remove_oidc().await.unwrap();
	let refused = f.auth.provision_account("client-43", &AccountSpec { username: "other".into(), ..spec }, "billing").await;
	assert!(matches!(refused, Err(CommonError::Invalid(_))));
}

#[actix_web::test]
async fn forged_or_replayed_callbacks_are_refused() {
	let f = fixture(AccountMatching::Email, AccountCreation::Automatic).await;
	let claims = json!({ "sub": "dave-sub", "email": "dave@example.com", "email_verified": true });
	let start = f.auth.begin_sso(CALLBACK, sign_in()).await.unwrap();
	let (state, code) = f.idp.approve(&start.url, claims.clone(), json!({}));
	let other_browser = f.auth.finish_sso(&state, &code, Some("another-browser"), &client()).await;
	assert_eq!(other_browser.unwrap_err().failure, SsoFailure::Expired);
	let replayed = f.auth.finish_sso(&state, &code, Some(&start.binding), &client()).await;
	assert_eq!(replayed.unwrap_err().failure, SsoFailure::Expired);
	let mut wrong_nonce = claims.clone();
	wrong_nonce["nonce"] = json!("not-the-panels-nonce");
	assert_eq!(f.refused(wrong_nonce).await, SsoFailure::Provider);
	let start = f.auth.begin_sso(CALLBACK, sign_in()).await.unwrap();
	let (state, _) = f.idp.approve(&start.url, claims, json!({}));
	let bad_code = f.auth.finish_sso(&state, "made-up-code", Some(&start.binding), &client()).await;
	assert_eq!(bad_code.unwrap_err().failure, SsoFailure::Provider);
}

#[actix_web::test]
async fn a_connected_provider_account_cannot_move() {
	let f = fixture(AccountMatching::None, AccountCreation::ExistingOnly).await;
	let erin = f.add_user("erin", "erin@example.com").await;
	let frank = f.add_user("frank", "frank@example.com").await;
	let claims = json!({ "sub": "erin-sub" });
	assert!(matches!(f.attempt(SsoIntent::Link { user_id: erin }, claims.clone(), json!({})).await, Ok(SsoOutcome::Linked { .. })));
	let stolen = f.attempt(SsoIntent::Link { user_id: frank }, claims, json!({})).await.unwrap_err();
	assert_eq!(stolen.failure, SsoFailure::Taken);
	assert!(stolen.linking);
	f.auth.change_password(erin, "user-password", "new-password", None, false, &client()).await.unwrap();
	assert!(f.auth.sso_identities(erin).await.unwrap().is_empty());
}

#[actix_web::test]
async fn checking_and_turning_off_the_provider() {
	let f = fixture(AccountMatching::Email, AccountCreation::ExistingOnly).await;
	let check = f.auth.check_oidc(None).await.unwrap();
	assert_eq!(check.issuer, f.idp.issuer);
	assert!(check.userinfo_endpoint.is_some());
	assert_eq!(f.auth.sso_button().await.unwrap().as_deref(), Some("Example ID"));
	let mut config = f.auth.oidc_config().await.unwrap().unwrap();
	config.enabled = false;
	config.client_secret = None;
	let saved = f.auth.save_oidc(config).await.unwrap();
	assert_eq!(saved.client_secret.as_deref(), Some(CLIENT_SECRET));
	assert_eq!(f.auth.sso_button().await.unwrap(), None);
	assert!(matches!(f.auth.begin_sso(CALLBACK, sign_in()).await, Err(CommonError::Invalid(_))));
}
