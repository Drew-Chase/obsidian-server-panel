use obsidian_auth::{AuthService, ClientInfo, SecretBox, generate_token};
use obsidian_common::{CommonError, EventBus, Paths};
use obsidian_db::Db;
use ssh_key::{Algorithm, HashAlg, PrivateKey};

async fn service() -> (tempfile::TempDir, AuthService) {
	let dir = tempfile::tempdir().unwrap();
	let paths = Paths::new(dir.path()).unwrap();
	let db = Db::open(&paths).await.unwrap();
	let secrets = SecretBox::load_or_create(paths.data_dir()).unwrap();
	(dir, AuthService::new(db, EventBus::new(), secrets))
}

fn client() -> ClientInfo {
	ClientInfo { ip: "10.0.0.1".to_owned(), user_agent: Some("test".to_owned()) }
}

fn fresh_key(comment: &str) -> (String, String) {
	let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
	let mut public = key.public_key().clone();
	public.set_comment(comment);
	(public.to_openssh().unwrap(), key.public_key().fingerprint(HashAlg::Sha256).to_string())
}

#[tokio::test]
async fn keys_are_validated_listed_and_deduplicated() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, &generate_token()).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;

	let (line, fingerprint) = fresh_key("laptop");
	let added = auth.add_ssh_key(user, "", &line).await.unwrap();
	assert_eq!(added.name, "laptop", "the key's comment names it when no name is given");
	assert_eq!(added.fingerprint, fingerprint);
	assert_eq!(added.algorithm, "ssh-ed25519");

	assert!(matches!(auth.add_ssh_key(user, "again", &line).await, Err(CommonError::Conflict(_))));
	assert!(matches!(auth.add_ssh_key(user, "junk", "ssh-ed25519 not-base64").await, Err(CommonError::Invalid(_))));
	let two_lines = format!("{line}\n{line}");
	assert!(matches!(auth.add_ssh_key(user, "two", &two_lines).await, Err(CommonError::Invalid(_))));
	let (nameless, _) = fresh_key("");
	assert!(matches!(auth.add_ssh_key(user, &"x".repeat(65), &nameless).await, Err(CommonError::Invalid(_))));
	let unnamed = auth.add_ssh_key(user, " ", &nameless).await.unwrap();
	assert_eq!(unnamed.name, "ssh-ed25519", "a key without a comment is named after its type");

	assert_eq!(auth.list_ssh_keys(user).await.unwrap().len(), 2);
	auth.delete_ssh_key(user, unnamed.id).await.unwrap();
	assert!(matches!(auth.delete_ssh_key(user + 1, added.id).await, Err(CommonError::NotFound(_))));
	auth.delete_ssh_key(user, added.id).await.unwrap();
	assert!(auth.list_ssh_keys(user).await.unwrap().is_empty());
}

#[tokio::test]
async fn sftp_key_login_follows_the_registered_key() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, &generate_token()).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;
	let (line, fingerprint) = fresh_key("laptop");
	let key = auth.add_ssh_key(user, "laptop", &line).await.unwrap();

	assert!(auth.sftp_key_login("someone", &fingerprint, &client()).await.is_err());
	let login = auth.sftp_key_login("root", &fingerprint, &client()).await.unwrap();
	assert_eq!(login.user.id, user);
	assert!(auth.revalidate_sftp(&login).await.unwrap().is_some());
	assert!(auth.list_ssh_keys(user).await.unwrap()[0].last_used_at.is_some());
	assert!(auth.security_events(user).await.unwrap().iter().any(|e| e.kind == "sftp_login"));

	auth.delete_ssh_key(user, key.id).await.unwrap();
	assert!(auth.revalidate_sftp(&login).await.unwrap().is_none(), "removing the key ends open connections");
	assert!(auth.sftp_key_login("root", &fingerprint, &client()).await.is_err());
}

const RSA_2048: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQC/xviwVHJdK8rslKcxdc+sim7WB/BkWyo9JHW8LmQFv3D7S9qC13kvGJD/9geS5uHi5Fa0pT0YE0Ty0WQeDdckTvkIYQA3dGFDXfLBF33JwCg+f/XGuLrfCPTjCbfDSwzV0585PAcLKS5ZJqI0r0nlS0BIw51UfWKCl6TR+bWsf8tcETGoZnK/KDHSLYvH4GtHofUEHSbozC2ZjKksqFKSMBvr/G3yCPD4yvhI3vUCGCV3ZWHyL6fRouekObUW9VKLsQpmoGaIz8CW/GiZGpTwFgXGKKKaR1Fi/QhBIeZLAHF92lfcirM6FQFHZPB47gZSPOX1puiKxrHkqV2p8ZCN rsa2048";
const RSA_1024: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAAgQDAN4/WG3MbKKz5XmadAoZPdCJRRUIWpqRkGItOkLceBdSZUBpTR4YJqma1w3RvExFJ0/Gj9CUFtVX0SHCJfIKteX+Xd6mtjZC5x5sKlZEaGxrB7muP6WHHlvaPG3wpqy/PpzCxlk5/IbLi7MxlAPZmxf94WecrHLiT1AKo8iaUBw== rsa1024";
const ECDSA_P256: &str = "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBBXEEfu/9OkhfK85bbYT9RzJ1+6/5+q44E4C1/Z/f2P9aCKrRDqdj+nGAIiNMcBGXyWJqidtkJL1S+tU11htFlQ= ec";
const SECURITY_KEY: &str = "sk-ssh-ed25519@openssh.com AAAAGnNrLXNzaC1lZDI1NTE5QG9wZW5zc2guY29tAAAAIGEhzUEfMDQXtBWjjEvHV1k8GwFcT+X2cHMQF3DvEdVwAAAABHNzaDo= sk";

#[tokio::test]
async fn only_strong_key_types_are_accepted() {
	let (_dir, auth) = service().await;
	auth.bootstrap_admin("root", None, &generate_token()).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;

	assert_eq!(auth.add_ssh_key(user, "rsa", RSA_2048).await.unwrap().algorithm, "ssh-rsa");
	assert_eq!(auth.add_ssh_key(user, "ecdsa", ECDSA_P256).await.unwrap().algorithm, "ecdsa-sha2-nistp256");
	assert!(matches!(auth.add_ssh_key(user, "weak", RSA_1024).await, Err(CommonError::Invalid(_))));
	assert!(matches!(auth.add_ssh_key(user, "token", SECURITY_KEY).await, Err(CommonError::Invalid(_))));
}

#[tokio::test]
async fn a_password_change_removes_keys_unless_kept() {
	let (_dir, auth) = service().await;
	let password = generate_token();
	auth.bootstrap_admin("root", None, &password).await.unwrap();
	let user = auth.list_users().await.unwrap()[0].id;
	auth.add_ssh_key(user, "laptop", &fresh_key("laptop").0).await.unwrap();

	let second = generate_token();
	auth.change_password(user, &password, &second, None, true, &client()).await.unwrap();
	assert_eq!(auth.list_ssh_keys(user).await.unwrap().len(), 1);
	auth.change_password(user, &second, &generate_token(), None, false, &client()).await.unwrap();
	assert!(auth.list_ssh_keys(user).await.unwrap().is_empty(), "a key added with a leaked password must not outlive it");
}
