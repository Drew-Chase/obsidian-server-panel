use std::net::IpAddr;

use obsidian_auth::{ApiTokenRequest, AuthService, ClientInfo, NewUser, Permission, SecretBox, generate_token};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;

struct Fixture {
	_dir: tempfile::TempDir,
	db: Db,
	auth: AuthService,
	admin: i64,
	member: i64,
}

fn ip(value: &str) -> Option<IpAddr> {
	Some(value.parse().unwrap())
}

fn user(name: &str) -> NewUser {
	NewUser {
		username: name.into(),
		email: None,
		password: generate_token(),
		is_admin: name == "admin",
		instance_limit: None,
	}
}

async fn fixture() -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db.clone(), EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let admin = auth.create_first_admin(&user("admin")).await.unwrap().id;
	let member = auth.create_user(admin, &user("member")).await.unwrap().id;
	Fixture { _dir: dir, db, auth, admin, member }
}

impl Fixture {
	async fn instance(&self, owner: i64) -> i64 {
		sqlx::query_scalar(
			"INSERT INTO instances (owner_id, name, loader, mc_version, directory) VALUES (?, 's', 'vanilla', '1.21', 's') RETURNING id",
		)
		.bind(owner)
		.fetch_one(self.db.pool())
		.await
		.unwrap()
	}

	async fn share(&self, instance: i64, user: i64, permissions: Permission) {
		sqlx::query("INSERT INTO instance_members (instance_id, user_id, role, permissions) VALUES (?, ?, 'viewer', ?)")
			.bind(instance)
			.bind(user)
			.bind(i64::from(permissions.bits()))
			.execute(self.db.pool())
			.await
			.unwrap();
	}
}

fn limited(permissions: &[&str], instances: Vec<i64>) -> ApiTokenRequest {
	ApiTokenRequest {
		permissions: Some(permissions.iter().map(|name| (*name).to_owned()).collect()),
		instance_ids: Some(instances),
		..ApiTokenRequest::named("limited")
	}
}

#[tokio::test]
async fn limited_admin_tokens_reach_only_their_servers_and_permissions() {
	let f = fixture().await;
	let first = f.instance(f.member).await;
	let second = f.instance(f.member).await;
	let created = f.auth.create_api_token(f.admin, &limited(&["console.read", "power.start"], vec![first])).await.unwrap();
	assert_eq!(created.info.permissions.as_deref(), Some(&["console.read", "power.start"][..]));
	assert_eq!(created.info.instance_ids, Some(vec![first]));

	let token = f.auth.user_for_api_token(&created.token, None).await.unwrap().unwrap();
	assert!(!token.is_admin, "a limited token never acts as an administrator");
	assert!(token.is_limited());
	let granted = f.auth.instance_permission(&token, first).await.unwrap();
	assert_eq!(granted, Permission::CONSOLE_READ | Permission::POWER_START);
	assert!(f.auth.instance_permission(&token, second).await.unwrap().is_empty());

	let unlimited = f.auth.create_api_token(f.admin, &ApiTokenRequest::named("full")).await.unwrap();
	let full = f.auth.user_for_api_token(&unlimited.token, None).await.unwrap().unwrap();
	assert!(full.is_admin && !full.is_limited());
	assert_eq!(f.auth.instance_permission(&full, second).await.unwrap(), Permission::all());
}

#[tokio::test]
async fn limits_never_exceed_what_the_member_holds() {
	let f = fixture().await;
	let shared = f.instance(f.admin).await;
	let private = f.instance(f.admin).await;
	f.share(shared, f.member, Permission::CONSOLE_READ).await;

	let request = ApiTokenRequest { permissions: Some(vec!["console.read".into(), "files.write".into()]), ..ApiTokenRequest::named("t") };
	let created = f.auth.create_api_token(f.member, &request).await.unwrap();
	let token = f.auth.user_for_api_token(&created.token, None).await.unwrap().unwrap();
	assert_eq!(f.auth.instance_permission(&token, shared).await.unwrap(), Permission::CONSOLE_READ);
	assert!(f.auth.instance_permission(&token, private).await.unwrap().is_empty());

	let refused = f.auth.create_api_token(f.member, &limited(&["console.read"], vec![private])).await;
	assert!(matches!(refused, Err(CommonError::Invalid(_))));
	let missing = f.auth.create_api_token(f.member, &limited(&["console.read"], vec![9999])).await;
	assert!(matches!(missing, Err(CommonError::Invalid(_))));
}

#[tokio::test]
async fn rejects_malformed_limits() {
	let f = fixture().await;
	let instance = f.instance(f.admin).await;
	let cases = [
		limited(&["console.nope"], vec![instance]),
		limited(&[], vec![instance]),
		limited(&["console.read"], vec![]),
		ApiTokenRequest { allowed_ips: vec!["example.com".into()], ..ApiTokenRequest::named("t") },
		ApiTokenRequest { expires_at: Some(chrono::Utc::now() - chrono::Duration::hours(1)), ..ApiTokenRequest::named("t") },
		ApiTokenRequest { expires_at: Some(chrono::Utc::now() + chrono::Duration::days(4000)), ..ApiTokenRequest::named("t") },
	];
	for request in cases {
		assert!(matches!(f.auth.create_api_token(f.admin, &request).await, Err(CommonError::Invalid(_))), "{request:?}");
	}
	assert!(f.auth.list_api_tokens(f.admin).await.unwrap().is_empty());
}

#[tokio::test]
async fn address_limits_refuse_other_networks_and_record_the_last_address() {
	let f = fixture().await;
	let request = ApiTokenRequest {
		allowed_ips: vec!["203.0.113.0/24".into(), "2001:db8::1".into()],
		expires_at: Some(chrono::Utc::now() + chrono::Duration::days(2)),
		..ApiTokenRequest::named("ci")
	};
	let created = f.auth.create_api_token(f.admin, &request).await.unwrap();
	assert_eq!(created.info.allowed_ips, ["203.0.113.0/24", "2001:db8::1/128"]);
	assert!(created.info.expires_at.is_some());

	let user = f.auth.user_for_api_token(&created.token, ip("203.0.113.40")).await.unwrap().unwrap();
	assert!(user.is_admin && !user.is_limited(), "address limits alone keep the owner's rights");
	assert!(f.auth.user_for_api_token(&created.token, ip("::ffff:203.0.113.41")).await.unwrap().is_some());
	assert!(f.auth.user_for_api_token(&created.token, ip("2001:db8::1")).await.unwrap().is_some());
	for refused in [ip("198.51.100.7"), ip("2001:db8::2"), None] {
		assert!(matches!(f.auth.user_for_api_token(&created.token, refused).await, Err(CommonError::Forbidden(_))));
	}
	let listed = f.auth.list_api_tokens(f.admin).await.unwrap();
	assert_eq!(listed[0].last_used_ip.as_deref(), Some("2001:db8::1"));
	assert!(listed[0].last_used_at.is_some());
}

#[tokio::test]
async fn sftp_token_logins_keep_their_limits() {
	let f = fixture().await;
	let first = f.instance(f.admin).await;
	let second = f.instance(f.admin).await;
	let request = ApiTokenRequest { allowed_ips: vec!["10.0.0.0/8".into()], ..limited(&["files.sftp", "files.read"], vec![first]) };
	let created = f.auth.create_api_token(f.admin, &request).await.unwrap();

	let outside = ClientInfo { ip: "192.0.2.1".into(), user_agent: None };
	assert!(matches!(f.auth.sftp_token_login("admin", &created.token, &outside).await, Err(CommonError::Unauthorized(_))));
	let events = f.auth.security_events(f.admin).await.unwrap();
	assert!(events.iter().any(|event| event.kind == "sftp_login_blocked"));

	let inside = ClientInfo { ip: "10.1.2.3".into(), user_agent: None };
	let login = f.auth.sftp_token_login("admin", &created.token, &inside).await.unwrap().unwrap();
	let current = f.auth.revalidate_sftp(&login).await.unwrap().unwrap();
	assert!(current.is_limited());
	assert_eq!(f.auth.instance_permission(&current, first).await.unwrap(), Permission::FILES_SFTP | Permission::FILES_READ);
	assert!(f.auth.instance_permission(&current, second).await.unwrap().is_empty());

	f.auth.revoke_api_token(f.admin, created.info.id).await.unwrap();
	assert!(f.auth.revalidate_sftp(&login).await.unwrap().is_none());
}
