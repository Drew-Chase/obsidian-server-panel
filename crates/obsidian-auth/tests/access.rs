use obsidian_auth::{ApiTokenRequest, AuthService, AuthUser, ClientInfo, NewUser, SecretBox, generate_token};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;

struct Fixture {
	_dir: tempfile::TempDir,
	auth: AuthService,
	id: i64,
	password: String,
}

fn client(ip: &str) -> ClientInfo {
	ClientInfo { ip: ip.to_owned(), user_agent: None }
}

async fn fixture() -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db, EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let password = generate_token();
	let admin = NewUser {
		username: "admin".into(),
		email: Some("admin@example.com".into()),
		password: password.clone(),
		is_admin: true,
		instance_limit: None,
	};
	let id = auth.create_first_admin(&admin).await.unwrap().id;
	let code = auth.request_email_verification(id).await.unwrap().code;
	auth.confirm_email(id, &code).await.unwrap();
	Fixture { _dir: dir, auth, id, password }
}

impl Fixture {
	async fn events(&self) -> Vec<String> {
		self.auth.security_events(self.id).await.unwrap().into_iter().map(|event| event.kind).collect()
	}
}

#[tokio::test]
async fn every_reset_path_revokes_sessions_tokens_and_addresses() {
	let f = fixture().await;
	for (path, event) in [("email", "password_reset"), ("admin", "password_reset_by_admin"), ("cli", "password_reset_by_cli")] {
		let home = client("10.0.0.1");
		f.auth.trust_ip(f.id, &home).await.unwrap();
		let session = f.auth.start_session(f.id, &home).await.unwrap();
		let token = f.auth.create_api_token(f.id, &ApiTokenRequest::named("ci")).await.unwrap().token;
		let new = generate_token();
		match path {
			"email" => {
				let request = f.auth.request_password_reset("admin@example.com").await.unwrap().unwrap();
				f.auth.complete_password_reset(&request.token, &new, &home).await.unwrap();
			}
			"admin" => f.auth.set_user_password(f.id, f.id, &new).await.unwrap(),
			_ => f.auth.reset_password("admin", &new).await.unwrap(),
		}
		assert!(f.auth.user_for_session(&session).await.unwrap().is_none(), "{path}");
		assert!(f.auth.user_for_api_token(&token, None).await.unwrap().is_none(), "{path}");
		assert!(f.auth.list_trusted_ips(f.id).await.unwrap().is_empty(), "{path}");
		assert!(f.events().await.iter().any(|kind| kind == event), "{path}");
	}
}

#[tokio::test]
async fn changing_a_password_keeps_the_current_address_and_offers_to_keep_tokens() {
	let f = fixture().await;
	let home = client("10.0.0.1");
	f.auth.trust_ip(f.id, &home).await.unwrap();
	f.auth.trust_ip(f.id, &client("10.0.0.2")).await.unwrap();
	let token = f.auth.create_api_token(f.id, &ApiTokenRequest::named("ci")).await.unwrap().token;
	let second = generate_token();
	f.auth.change_password(f.id, &f.password, &second, None, true, &home).await.unwrap();
	assert!(f.auth.user_for_api_token(&token, None).await.unwrap().is_some());
	let trusted = f.auth.list_trusted_ips(f.id).await.unwrap();
	assert_eq!(trusted.iter().map(|known| known.ip.as_str()).collect::<Vec<_>>(), ["10.0.0.1"]);
	f.auth.change_password(f.id, &second, &generate_token(), None, false, &home).await.unwrap();
	assert!(f.auth.user_for_api_token(&token, None).await.unwrap().is_none());
}

#[tokio::test]
async fn sftp_passwords_follow_the_new_address_rules() {
	let f = fixture().await;
	let away = client("203.0.113.7");
	let refused = f.auth.sftp_password_login("admin", &f.password, &away, true).await;
	assert!(matches!(refused, Err(CommonError::Unauthorized(_))), "an unverified address must not get in");
	assert_eq!(f.auth.list_notifications(f.id).await.unwrap()[0].title, "SFTP sign-in refused");

	f.auth.trust_ip(f.id, &away).await.unwrap();
	assert!(f.auth.sftp_password_login("admin", &f.password, &away, true).await.is_ok());
	let elsewhere = client("203.0.113.8");
	f.auth.sftp_password_login("admin", &f.password, &elsewhere, false).await.unwrap();
	assert_eq!(f.auth.list_notifications(f.id).await.unwrap()[0].title, "New sign-in location");
	assert!(f.auth.sftp_password_login("admin", "wrong", &away, false).await.is_err());
	let events = f.events().await;
	for kind in ["sftp_login", "sftp_login_failed", "sftp_login_blocked"] {
		assert!(events.iter().any(|event| event == kind), "{kind}");
	}
}

#[tokio::test]
async fn open_sftp_sessions_end_with_their_credentials() {
	let f = fixture().await;
	let home = client("10.0.0.1");
	let token = f.auth.create_api_token(f.id, &ApiTokenRequest::named("ci")).await.unwrap();
	let by_token = f.auth.sftp_token_login("admin", &token.token, &home).await.unwrap().unwrap();
	let by_password = f.auth.sftp_password_login("admin", &f.password, &home, false).await.unwrap();
	assert!(f.auth.sftp_token_login("admin", &f.password, &home).await.unwrap().is_none());
	assert!(f.auth.sftp_token_login("other", &token.token, &home).await.is_err());
	assert!(f.auth.sftp_token_login("ADMIN", &token.token, &home).await.unwrap().is_some());

	let user: AuthUser = f.auth.revalidate_sftp(&by_token).await.unwrap().unwrap();
	assert_eq!(user.id, f.id);
	f.auth.change_password(f.id, &f.password, &generate_token(), None, true, &home).await.unwrap();
	assert!(f.auth.revalidate_sftp(&by_password).await.unwrap().is_none());
	assert!(f.auth.revalidate_sftp(&by_token).await.unwrap().is_some());
	f.auth.revoke_api_token(f.id, token.info.id).await.unwrap();
	assert!(f.auth.revalidate_sftp(&by_token).await.unwrap().is_none());
}
