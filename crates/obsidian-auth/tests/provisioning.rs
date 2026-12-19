use obsidian_auth::{
	AccountSpec, AuthService, AuthUser, ClientInfo, NewUser, Permission, Provisioned, SERVICE_TOKEN_PREFIX, SecretBox,
};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;

struct Fixture {
	_dir: tempfile::TempDir,
	db: Db,
	auth: AuthService,
	admin: i64,
}

async fn fixture() -> Fixture {
	let dir = tempfile::tempdir().unwrap();
	let db = Db::open(&Paths::new(dir.path()).unwrap()).await.unwrap();
	let auth = AuthService::new(db.clone(), EventBus::new(), SecretBox::load_or_create(dir.path()).unwrap());
	let admin = NewUser {
		username: "admin".into(),
		email: None,
		password: "admin-password".into(),
		is_admin: true,
		instance_limit: None,
	};
	let admin = auth.create_first_admin(&admin).await.unwrap().id;
	Fixture { _dir: dir, db, auth, admin }
}

fn spec(password: &str, limit: Option<i64>) -> AccountSpec {
	AccountSpec {
		username: "customer".into(),
		email: Some("customer@example.com".into()),
		password: Some(password.into()),
		instance_limit: limit,
	}
}

fn profile(provisioned: Provisioned) -> (bool, obsidian_auth::UserProfile) {
	match provisioned {
		Provisioned::Created(profile) => (true, profile),
		Provisioned::Updated(profile) => (false, profile),
	}
}

#[tokio::test]
async fn repeating_a_provisioning_call_changes_nothing() {
	let f = fixture().await;
	let (created, account) = profile(f.auth.provision_account("client-7", &spec("first-password", Some(3)), "billing").await.unwrap());
	assert!(created);
	assert_eq!(account.external_id.as_deref(), Some("client-7"));
	assert_eq!(account.instance_limit, 3);
	assert!(!account.is_admin);

	let client = ClientInfo { ip: "10.0.0.2".into(), user_agent: None };
	let session = f.auth.start_session(account.id, &client).await.unwrap();
	let (created, again) = profile(f.auth.provision_account("client-7", &spec("first-password", Some(3)), "billing").await.unwrap());
	assert!(!created);
	assert_eq!(again.id, account.id);
	assert!(f.auth.user_for_session(&session).await.unwrap().is_some(), "an unchanged password keeps the user signed in");

	let (_, raised) = profile(f.auth.provision_account("client-7", &spec("second-password", Some(5)), "billing").await.unwrap());
	assert_eq!(raised.instance_limit, 5);
	assert!(f.auth.user_for_session(&session).await.unwrap().is_none(), "a new password signs the user out");

	let renamed = AccountSpec { username: "someone-else".into(), ..spec("second-password", None) };
	assert!(matches!(f.auth.provision_account("client-7", &renamed, "billing").await, Err(CommonError::Conflict(_))));
	let taken = f.auth.provision_account("client-8", &spec("third-password", None), "billing").await;
	assert!(matches!(taken, Err(CommonError::Conflict(_))), "the username belongs to client-7");
	let missing = AccountSpec { username: "newcomer".into(), email: None, password: None, instance_limit: None };
	assert!(matches!(f.auth.provision_account("client-9", &missing, "billing").await, Err(CommonError::Invalid(_))));

	f.auth.deprovision_account(account.id, "billing").await.unwrap();
	assert!(f.auth.user_by_external_id("client-7").await.unwrap().is_none());
}

#[tokio::test]
async fn provisioning_cannot_take_over_a_promoted_administrator() {
	let f = fixture().await;
	let (_, account) = profile(f.auth.provision_account("client-1", &spec("first-password", None), "billing").await.unwrap());
	sqlx::query("UPDATE users SET is_admin = 1 WHERE id = ?").bind(account.id).execute(f.db.pool()).await.unwrap();

	let (_, same) = profile(f.auth.provision_account("client-1", &spec("first-password", Some(2)), "billing").await.unwrap());
	assert_eq!(same.instance_limit, 2, "unchanged credentials still apply");
	let new_password = f.auth.provision_account("client-1", &spec("other-password", None), "billing").await;
	assert!(matches!(new_password, Err(CommonError::Conflict(_))));
	let new_email = AccountSpec { email: Some("attacker@example.com".into()), ..spec("first-password", None) };
	assert!(matches!(f.auth.provision_account("client-1", &new_email, "billing").await, Err(CommonError::Conflict(_))));
	assert_eq!(f.auth.profile(account.id).await.unwrap().email.as_deref(), Some("customer@example.com"));
}

#[tokio::test]
async fn service_tokens_resolve_until_revoked() {
	let f = fixture().await;
	let created = f.auth.create_service_token(f.admin, "billing").await.unwrap();
	assert!(created.token.starts_with(SERVICE_TOKEN_PREFIX));
	let client = f.auth.service_for_token(&created.token).await.unwrap().expect("valid token");
	assert_eq!(client.token_id, Some(created.info.id));
	assert!(f.auth.user_for_api_token(&created.token, None).await.unwrap().is_none(), "never a user token");
	assert!(f.auth.service_for_token("obs_svc_unknown").await.unwrap().is_none());

	f.auth.revoke_service_token(f.admin, created.info.id).await.unwrap();
	assert!(f.auth.service_for_token(&created.token).await.unwrap().is_none());
	assert!(f.auth.list_service_tokens().await.unwrap().is_empty());

	assert!(f.auth.pin_service_token("too-short").is_err());
	let pinned = "a-provisioning-token-from-the-environment";
	f.auth.pin_service_token(pinned).unwrap();
	assert!(f.auth.has_pinned_service_token());
	let client = f.auth.service_for_token(pinned).await.unwrap().expect("pinned token");
	assert_eq!(client.token_id, None);
}

#[tokio::test]
async fn suspension_is_idempotent_and_limits_members() {
	let f = fixture().await;
	let (_, owner) = profile(f.auth.provision_account("owner-1", &spec("owner-password", None), "billing").await.unwrap());
	let member = NewUser {
		username: "member".into(),
		email: None,
		password: "member-password".into(),
		is_admin: false,
		instance_limit: None,
	};
	let member = f.auth.create_user(f.admin, &member).await.unwrap();
	sqlx::query(
		"INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (1, ?, 'test', 'vanilla', '1.21.4', 'instances/1')",
	)
	.bind(owner.id)
	.execute(f.db.pool())
	.await
	.unwrap();
	let operator = (Permission::CONSOLE_READ | Permission::CONSOLE_SEND | Permission::POWER_START).bits();
	sqlx::query("INSERT INTO instance_members (instance_id, user_id, role, permissions) VALUES (1, ?, 'operator', ?)")
		.bind(member.id)
		.bind(i64::from(operator))
		.execute(f.db.pool())
		.await
		.unwrap();
	let as_user = |profile: &obsidian_auth::UserProfile| AuthUser { id: profile.id, username: profile.username.clone(), two_factor_pending: false, is_admin: false, scope: None };
	assert!(f.auth.instance_permission(&as_user(&member), 1).await.unwrap().contains(Permission::POWER_START));

	assert!(f.auth.suspend_user(owner.id, Some("Unpaid invoice"), "billing").await.unwrap());
	assert!(!f.auth.suspend_user(owner.id, Some("Unpaid invoice"), "billing").await.unwrap());
	let suspended = f.auth.profile(owner.id).await.unwrap();
	assert!(suspended.suspended_at.is_some());
	assert_eq!(suspended.suspension_reason.as_deref(), Some("Unpaid invoice"));
	assert_eq!(f.auth.instance_permission(&as_user(&owner), 1).await.unwrap(), Permission::SUSPENDED);
	assert_eq!(f.auth.instance_permission(&as_user(&member), 1).await.unwrap(), Permission::CONSOLE_READ);
	let admin = AuthUser { id: f.admin, username: "admin".into(), is_admin: true, two_factor_pending: false, scope: None };
	assert_eq!(f.auth.instance_permission(&admin, 1).await.unwrap(), Permission::all());

	let promote = obsidian_auth::UserUpdate { email: None, is_admin: Some(true), instance_limit: None };
	assert!(matches!(f.auth.update_user(f.admin, owner.id, &promote).await, Err(CommonError::Conflict(_))));
	assert!(matches!(f.auth.suspend_user(f.admin, None, "billing").await, Err(CommonError::Conflict(_))));

	assert!(f.auth.unsuspend_user(owner.id, "billing").await.unwrap());
	assert!(!f.auth.unsuspend_user(owner.id, "billing").await.unwrap());
	assert_eq!(f.auth.instance_permission(&as_user(&owner), 1).await.unwrap(), Permission::all());
	assert!(f.auth.instance_permission(&as_user(&member), 1).await.unwrap().contains(Permission::POWER_START));

	sqlx::query("UPDATE instances SET suspended_at = unixepoch() WHERE id = 1").execute(f.db.pool()).await.unwrap();
	assert_eq!(f.auth.instance_permission(&as_user(&owner), 1).await.unwrap(), Permission::SUSPENDED);
}
