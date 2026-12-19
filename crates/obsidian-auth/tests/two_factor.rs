use std::time::{SystemTime, UNIX_EPOCH};

use obsidian_auth::{
	ApiTokenRequest, AuthService, AuthUser, ClientInfo, LoginOutcome, LoginRequest, NewUser, SecretBox,
	TWO_FACTOR_POLICY_KEY, TwoFactorPolicy, generate_token,
};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;
use totp_rs::{Builder, Secret};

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

fn login(username: &str, password: &str, totp: Option<&str>) -> LoginRequest {
	LoginRequest {
		username: username.to_owned(),
		password: password.to_owned(),
		totp_code: totp.map(str::to_owned),
		email_code: None,
	}
}

fn new_user(username: &str, password: &str) -> NewUser {
	NewUser {
		username: username.to_owned(),
		email: None,
		password: password.to_owned(),
		is_admin: false,
		instance_limit: None,
	}
}

fn current_code(secret: &str) -> String {
	let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
	let secret = Secret::try_from_base32(secret).unwrap();
	Builder::new().with_secret(secret).build().unwrap().generate(now).to_string()
}

async fn enrol(auth: &AuthService, user: &AuthUser) -> Vec<String> {
	let setup = auth.totp_setup(user).await.unwrap();
	auth.totp_confirm(user, &current_code(&setup.secret)).await.unwrap()
}

async fn session_user(auth: &AuthService, outcome: LoginOutcome) -> (String, AuthUser) {
	let LoginOutcome::Authenticated { session_token, .. } = outcome else {
		panic!("expected a session")
	};
	let user = auth.user_for_session(&session_token).await.unwrap().unwrap();
	(session_token, user)
}

#[tokio::test]
async fn sessions_are_listed_and_signed_out_one_by_one_or_all_but_current() {
	let (_dir, auth) = service().await;
	let admin = auth.create_first_admin(&new_user("admin", &generate_token())).await.unwrap();
	let other = auth.create_user(admin.id, &new_user("other", &generate_token())).await.unwrap();
	let first = auth.start_session(admin.id, &client("10.0.2.1")).await.unwrap();
	let second = auth.start_session(admin.id, &client("10.0.2.2")).await.unwrap();
	let third = auth.start_session(admin.id, &client("10.0.2.3")).await.unwrap();
	let foreign = auth.start_session(other.id, &client("10.0.2.9")).await.unwrap();

	let listed = auth.list_sessions(admin.id, Some(&first)).await.unwrap();
	assert_eq!(listed.len(), 3);
	assert!(listed[0].current);
	assert_eq!(listed[0].ip.as_deref(), Some("10.0.2.1"));
	assert!(listed[1..].iter().all(|session| !session.current));

	let second_id = listed.iter().find(|session| session.ip.as_deref() == Some("10.0.2.2")).unwrap().id;
	let foreign_id = auth.list_sessions(other.id, None).await.unwrap()[0].id;
	assert!(matches!(auth.revoke_session(admin.id, foreign_id).await, Err(CommonError::NotFound(_))));
	assert!(auth.user_for_session(&foreign).await.unwrap().is_some());

	auth.revoke_session(admin.id, second_id).await.unwrap();
	assert!(auth.user_for_session(&second).await.unwrap().is_none());
	assert!(auth.user_for_session(&third).await.unwrap().is_some());

	assert_eq!(auth.revoke_other_sessions(admin.id, Some(&first)).await.unwrap(), 1);
	assert!(auth.user_for_session(&third).await.unwrap().is_none());
	assert!(auth.user_for_session(&first).await.unwrap().is_some());
	assert_eq!(auth.list_sessions(admin.id, Some(&first)).await.unwrap().len(), 1);
	let kinds: Vec<String> = auth.security_events(admin.id).await.unwrap().into_iter().map(|e| e.kind).collect();
	assert!(kinds.contains(&"session_revoked".to_owned()));
	assert!(kinds.contains(&"sessions_revoked".to_owned()));
}

#[tokio::test]
async fn every_login_option_asks_for_a_code_on_trusted_addresses() {
	let (_dir, auth) = service().await;
	let password = generate_token();
	let admin = auth.create_first_admin(&new_user("admin", &password)).await.unwrap();
	let home = client("10.0.3.1");
	auth.trust_ip(admin.id, &home).await.unwrap();
	assert!(matches!(auth.set_totp_every_login(admin.id, true).await, Err(CommonError::Invalid(_))));

	let user = auth.user(admin.id).await.unwrap().unwrap();
	let codes = enrol(&auth, &user).await;
	let trusted = auth.login(&login("admin", &password, None), &home, false).await.unwrap();
	assert!(matches!(trusted, LoginOutcome::Authenticated { .. }));

	auth.set_totp_every_login(admin.id, true).await.unwrap();
	assert!(auth.profile(admin.id).await.unwrap().totp_every_login);
	let asked = auth.login(&login("admin", &password, None), &home, false).await.unwrap();
	assert!(matches!(asked, LoginOutcome::TotpRequired));
	let wrong = auth.login(&login("admin", &password, Some("000000")), &home, false).await;
	assert!(matches!(wrong, Err(CommonError::Unauthorized(_))));
	let with_code = auth.login(&login("admin", &password, Some(&codes[0])), &home, false).await.unwrap();
	assert!(matches!(with_code, LoginOutcome::Authenticated { .. }));

	auth.set_totp_every_login(admin.id, false).await.unwrap();
	let trusted = auth.login(&login("admin", &password, None), &home, false).await.unwrap();
	assert!(matches!(trusted, LoginOutcome::Authenticated { .. }));

	auth.set_totp_every_login(admin.id, true).await.unwrap();
	auth.totp_disable(&user, &password).await.unwrap();
	assert!(!auth.profile(admin.id).await.unwrap().totp_every_login);
}

#[tokio::test]
async fn required_policy_holds_users_at_enrolment_until_they_set_up_two_factor() {
	let (_dir, auth) = service().await;
	let admin_password = generate_token();
	let admin = auth.create_first_admin(&new_user("admin", &admin_password)).await.unwrap();
	let refused = auth.set_two_factor_policy(Some(admin.id), TwoFactorPolicy::Required).await;
	assert!(matches!(refused, Err(CommonError::Conflict(_))));
	assert_eq!(auth.two_factor_policy().await.unwrap(), TwoFactorPolicy::Optional);

	let password = generate_token();
	auth.create_user(admin.id, &new_user("member", &password)).await.unwrap();
	let token = auth.create_api_token(admin.id, &ApiTokenRequest::named("ci")).await.unwrap().token;
	auth.set_two_factor_policy(None, TwoFactorPolicy::Required).await.unwrap();
	assert!(auth.user_for_api_token(&token, None).await.unwrap().unwrap().two_factor_pending);

	let home = client("10.0.4.1");
	let outcome = auth.login(&login("member", &password, None), &home, false).await.unwrap();
	let (session, member) = session_user(&auth, outcome).await;
	assert!(member.two_factor_pending);
	assert_eq!(auth.profile(member.id).await.unwrap().two_factor_policy, TwoFactorPolicy::Required);
	let sftp = auth.sftp_password_login("member", &password, &home, false).await;
	assert!(matches!(sftp, Err(CommonError::Unauthorized(_))));

	enrol(&auth, &member).await;
	assert!(!auth.user_for_session(&session).await.unwrap().unwrap().two_factor_pending);
	let trusted = auth.login(&login("member", &password, None), &home, false).await.unwrap();
	assert!(matches!(trusted, LoginOutcome::Authenticated { .. }));

	auth.set_two_factor_policy(None, TwoFactorPolicy::EveryLogin).await.unwrap();
	let asked = auth.login(&login("member", &password, None), &home, false).await.unwrap();
	assert!(matches!(asked, LoginOutcome::TotpRequired));

	auth.totp_disable(&member, &password).await.unwrap();
	assert!(auth.user_for_session(&session).await.unwrap().unwrap().two_factor_pending);

	auth.set_setting(TWO_FACTOR_POLICY_KEY, "bogus").await.unwrap();
	assert_eq!(auth.two_factor_policy().await.unwrap(), TwoFactorPolicy::Optional);
	assert_eq!(auth.profile(admin.id).await.unwrap().two_factor_policy, TwoFactorPolicy::Optional);
	assert!(!auth.user_for_api_token(&token, None).await.unwrap().unwrap().two_factor_pending);
}
