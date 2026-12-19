use obsidian_auth::{
	AuthService, ClientInfo, EmailChange, LoginOutcome, LoginRequest, NewUser, SecretBox, UserUpdate, generate_token,
};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;

struct Fixture {
	_dir: tempfile::TempDir,
	auth: AuthService,
	admin: i64,
	password: String,
}

async fn fixture() -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db, EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let password = generate_token();
	let admin = auth.create_first_admin(&user("Admin", None, &password)).await.unwrap().id;
	Fixture { _dir: dir, auth, admin, password }
}

fn user(username: &str, email: Option<&str>, password: &str) -> NewUser {
	NewUser {
		username: username.to_owned(),
		email: email.map(str::to_owned),
		password: password.to_owned(),
		is_admin: false,
		instance_limit: None,
	}
}

fn client() -> ClientInfo {
	ClientInfo { ip: "10.0.0.9".to_owned(), user_agent: None }
}

fn login(username: &str, password: &str) -> LoginRequest {
	LoginRequest { username: username.to_owned(), password: password.to_owned(), totp_code: None, email_code: None }
}

fn conflict(result: Result<impl std::fmt::Debug, CommonError>, message: &str) {
	match result {
		Err(CommonError::Conflict(found)) => assert_eq!(found, message),
		other => panic!("expected a conflict, got {other:?}"),
	}
}

#[tokio::test]
async fn usernames_are_unique_regardless_of_case_and_sign_in_ignores_case() {
	let f = fixture().await;
	conflict(f.auth.create_user(f.admin, &user("admin", None, &f.password)).await, "username is already taken");
	let outcome = f.auth.login(&login("ADMIN", &f.password), &client(), false).await.unwrap();
	let LoginOutcome::Authenticated { user, .. } = outcome else { panic!("expected a session") };
	assert_eq!(user.username, "Admin");
	f.auth.reset_password("aDmIn", &generate_token()).await.unwrap();
}

#[tokio::test]
async fn emails_are_unique_regardless_of_case() {
	let f = fixture().await;
	let first = f.auth.create_user(f.admin, &user("first", Some(" Shared@Example.com "), &f.password)).await.unwrap();
	assert_eq!(first.email.as_deref(), Some("Shared@Example.com"));
	assert!(!first.email_verified);
	conflict(
		f.auth.create_user(f.admin, &user("second", Some("shared@example.COM"), &f.password)).await,
		"email address is already in use",
	);
	let second = f.auth.create_user(f.admin, &user("second", None, &f.password)).await.unwrap();
	let update = UserUpdate { email: Some("SHARED@example.com".into()), is_admin: None, instance_limit: None };
	conflict(f.auth.update_user(f.admin, second.id, &update).await, "email address is already in use");
	conflict(
		f.auth.update_email(second.id, &f.password, Some("shared@example.com"), false).await,
		"email address is already in use",
	);
}

#[tokio::test]
async fn a_new_address_replaces_the_old_one_only_once_its_code_is_confirmed() {
	let f = fixture().await;
	let change = f.auth.update_email(f.admin, &f.password, Some("admin@example.com"), true).await.unwrap();
	let EmailChange::VerificationRequired(sent) = change else { panic!("expected a code") };
	assert_eq!(sent.to, "admin@example.com");
	let profile = f.auth.profile(f.admin).await.unwrap();
	assert_eq!(profile.email, None);
	assert_eq!(profile.pending_email.as_deref(), Some("admin@example.com"));
	assert!(f.auth.request_password_reset("admin@example.com").await.unwrap().is_none());

	for _ in 0..4 {
		assert!(matches!(f.auth.confirm_email(f.admin, "000000x").await, Err(CommonError::Invalid(_))));
	}
	f.auth.confirm_email(f.admin, &sent.code).await.unwrap();
	let profile = f.auth.profile(f.admin).await.unwrap();
	assert_eq!(profile.email.as_deref(), Some("admin@example.com"));
	assert!(profile.email_verified);
	assert_eq!(profile.pending_email, None);
	assert!(f.auth.request_password_reset("ADMIN@example.com").await.unwrap().is_some());

	let other = f.auth.create_user(f.admin, &user("other", None, &f.password)).await.unwrap();
	conflict(
		f.auth.update_email(other.id, &f.password, Some("Admin@Example.com"), true).await,
		"email address is already in use",
	);
}

#[tokio::test]
async fn codes_stop_working_after_repeated_failures() {
	let f = fixture().await;
	let EmailChange::VerificationRequired(sent) =
		f.auth.update_email(f.admin, &f.password, Some("admin@example.com"), true).await.unwrap()
	else {
		panic!("expected a code")
	};
	for _ in 0..5 {
		assert!(f.auth.confirm_email(f.admin, "wrong").await.is_err());
	}
	assert!(f.auth.confirm_email(f.admin, &sent.code).await.is_err());
	let resent = f.auth.request_email_verification(f.admin).await.unwrap();
	assert_eq!(resent.to, "admin@example.com");
	assert!(f.auth.confirm_email(f.admin, &sent.code).await.is_err());
	f.auth.confirm_email(f.admin, &resent.code).await.unwrap();
}

#[tokio::test]
async fn confirming_an_address_takes_it_from_an_account_that_never_confirmed_it() {
	let f = fixture().await;
	let squatter = f.auth.create_user(f.admin, &user("squatter", Some("owner@example.com"), &f.password)).await.unwrap();
	let owner = f.auth.create_user(f.admin, &user("owner", None, &f.password)).await.unwrap();
	let EmailChange::VerificationRequired(sent) =
		f.auth.update_email(owner.id, &f.password, Some("owner@example.com"), true).await.unwrap()
	else {
		panic!("expected a code")
	};
	f.auth.confirm_email(owner.id, &sent.code).await.unwrap();
	assert_eq!(f.auth.profile(owner.id).await.unwrap().email.as_deref(), Some("owner@example.com"));
	assert_eq!(f.auth.profile(squatter.id).await.unwrap().email, None);
	let notices = f.auth.list_notifications(squatter.id).await.unwrap();
	assert!(notices.iter().any(|notice| notice.title == "Email address removed"));
}

#[tokio::test]
async fn an_emailed_sign_in_code_confirms_the_address() {
	let f = fixture().await;
	f.auth.update_email(f.admin, &f.password, Some("admin@example.com"), false).await.unwrap();
	assert!(!f.auth.profile(f.admin).await.unwrap().email_verified);
	let LoginOutcome::EmailCodeRequired { code, .. } =
		f.auth.login(&login("admin", &f.password), &client(), true).await.unwrap()
	else {
		panic!("expected an emailed code")
	};
	let request = LoginRequest { email_code: Some(code), ..login("admin", &f.password) };
	f.auth.login(&request, &client(), true).await.unwrap();
	assert!(f.auth.profile(f.admin).await.unwrap().email_verified);
}

#[tokio::test]
async fn a_pending_change_can_be_cancelled() {
	let f = fixture().await;
	f.auth.update_email(f.admin, &f.password, Some("admin@example.com"), true).await.unwrap();
	f.auth.cancel_email_change(f.admin).await.unwrap();
	assert_eq!(f.auth.profile(f.admin).await.unwrap().pending_email, None);
	assert!(matches!(f.auth.request_email_verification(f.admin).await, Err(CommonError::Invalid(_))));
}

#[tokio::test]
async fn migration_conflicts_are_reported_once_to_the_user_and_the_administrators() {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db.clone(), EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let password = generate_token();
	let admin = auth.create_first_admin(&user("admin", None, &password)).await.unwrap().id;
	let renamed = auth.create_user(admin, &user("drew-2", None, &password)).await.unwrap().id;
	sqlx::query(
		"INSERT INTO account_conflicts (user_id, kept_by, field, previous, replacement) VALUES (?, ?, 'username', 'DREW', 'drew-2')",
	)
	.bind(renamed)
	.bind(admin)
	.execute(db.pool())
	.await
	.unwrap();

	let reported = auth.report_account_conflicts().await.unwrap();
	assert_eq!(reported.len(), 1);
	assert!(auth.report_account_conflicts().await.unwrap().is_empty());
	for id in [admin, renamed] {
		let notices = auth.list_notifications(id).await.unwrap();
		assert_eq!(notices.iter().filter(|notice| notice.title == "Username changed").count(), 1);
	}
}
