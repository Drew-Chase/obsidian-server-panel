use serde::{Deserialize, Serialize, Serializer};
use sqlx::FromRow;
use utoipa::ToSchema;

use crate::TwoFactorPolicy;

fn to_rfc3339(timestamp: i64) -> String {
	chrono::DateTime::from_timestamp(timestamp, 0)
		.map(|at| at.to_rfc3339())
		.unwrap_or_default()
}

pub(crate) fn serialize_timestamp<S: Serializer>(timestamp: &i64, serializer: S) -> Result<S::Ok, S::Error> {
	serializer.serialize_str(&to_rfc3339(*timestamp))
}

pub(crate) fn serialize_optional_timestamp<S: Serializer>(timestamp: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
	Serialize::serialize(&timestamp.map(to_rfc3339), serializer)
}

#[derive(Debug, Clone)]
pub struct ClientInfo {
	pub ip: String,
	pub user_agent: Option<String>,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct UserProfile {
	pub id: i64,
	pub username: String,
	pub email: Option<String>,
	pub email_verified: bool,
	/// An address waiting for its emailed code; `email` changes once it is confirmed.
	pub pending_email: Option<String>,
	pub is_admin: bool,
	pub instance_limit: i64,
	pub totp_enabled: bool,
	/// The user asked for an authenticator code at every sign-in, even from a trusted address.
	pub totp_every_login: bool,
	/// The panel-wide rule set by an administrator.
	#[sqlx(try_from = "String")]
	pub two_factor_policy: TwoFactorPolicy,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	/// The id a billing system gave this account through the provisioning API.
	pub external_id: Option<String>,
	/// Set while the account is suspended: its servers stay stopped and it can only look.
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub suspended_at: Option<i64>,
	pub suspension_reason: Option<String>,
	/// False for an account created by single sign-on until its user sets a password.
	pub has_password: bool,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct SessionInfo {
	pub id: i64,
	/// The address the session signed in from.
	pub ip: Option<String>,
	pub user_agent: Option<String>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub last_seen_at: i64,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub expires_at: i64,
	/// The session making this request.
	pub current: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LoginRequest {
	pub username: String,
	pub password: String,
	pub totp_code: Option<String>,
	pub email_code: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewUser {
	pub username: String,
	pub email: Option<String>,
	pub password: String,
	#[serde(default)]
	pub is_admin: bool,
	pub instance_limit: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UserUpdate {
	/// Empty string clears the email address.
	pub email: Option<String>,
	pub is_admin: Option<bool>,
	pub instance_limit: Option<i64>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ApiTokenInfo {
	pub id: i64,
	pub name: String,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub expires_at: Option<i64>,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub last_used_at: Option<i64>,
	pub last_used_ip: Option<String>,
	/// Server permissions the token is limited to; `null` means every permission its owner holds.
	pub permissions: Option<Vec<&'static str>>,
	/// Servers the token is limited to; `null` means every server its owner can reach.
	pub instance_ids: Option<Vec<i64>>,
	/// Addresses and CIDR ranges the token works from; empty means any address.
	pub allowed_ips: Vec<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ApiTokenRequest {
	pub name: String,
	/// Days until the token expires. Ignored when `expires_at` is set; leave both out for a token that never expires.
	pub expires_in_days: Option<i64>,
	pub expires_at: Option<chrono::DateTime<chrono::Utc>>,
	/// Server permissions such as `console.read`. Leave out for every permission you hold. A limited token can't manage
	/// your account, create servers or use administrator routes.
	pub permissions: Option<Vec<String>>,
	/// Servers the token may reach. Leave out for every server you can reach; this also limits the token.
	pub instance_ids: Option<Vec<i64>>,
	/// IP addresses or CIDR ranges such as `203.0.113.0/24`. Empty allows any address.
	#[serde(default)]
	pub allowed_ips: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NewApiToken {
	#[serde(flatten)]
	pub info: ApiTokenInfo,
	/// Shown once; only its hash is stored.
	pub token: String,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct TrustedIp {
	pub id: i64,
	pub ip: String,
	pub user_agent: Option<String>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub first_seen: i64,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub last_seen: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct SecurityEvent {
	pub id: i64,
	pub kind: String,
	pub ip: Option<String>,
	pub details: Option<String>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct Notification {
	pub id: i64,
	pub kind: String,
	pub title: String,
	pub body: String,
	pub read: bool,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct Invite {
	pub id: i64,
	pub created_by: Option<i64>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub expires_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub used_at: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TotpSetup {
	/// Base32 secret for manual entry.
	pub secret: String,
	pub otpauth_url: String,
	pub qr_svg: String,
}

/// A duplicate username or email that the unique-account migration had to change.
#[derive(Debug, Clone, FromRow)]
pub struct AccountConflict {
	pub id: i64,
	pub user_id: i64,
	pub kept_by: Option<i64>,
	/// `username` or `email`.
	pub field: String,
	pub previous: String,
	/// The new username; `None` when the email address was removed.
	pub replacement: Option<String>,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct SshKeyInfo {
	pub id: i64,
	pub name: String,
	/// `ssh-ed25519`, `ecdsa-sha2-nistp256`, `ssh-rsa` and so on.
	pub algorithm: String,
	/// OpenSSH style `SHA256:...`.
	pub fingerprint: String,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub last_used_at: Option<i64>,
}

#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct PasskeyInfo {
	pub id: i64,
	pub name: String,
	/// The domain the passkey was created for. It signs in only while the public URL uses this domain.
	pub rp_id: String,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub last_used_at: Option<i64>,
}

/// A single sign-on account connected to a panel account.
#[derive(Debug, Clone, FromRow, Serialize, ToSchema)]
pub struct SsoIdentityInfo {
	pub id: i64,
	pub issuer: String,
	/// The address the provider reported at the last sign-in.
	pub email: Option<String>,
	#[serde(serialize_with = "serialize_timestamp")]
	#[schema(value_type = String)]
	pub created_at: i64,
	#[serde(serialize_with = "serialize_optional_timestamp")]
	#[schema(value_type = Option<String>)]
	pub last_used_at: Option<i64>,
}

impl ApiTokenRequest {
	pub fn named(name: impl Into<String>) -> Self {
		Self { name: name.into(), ..Self::default() }
	}
}
