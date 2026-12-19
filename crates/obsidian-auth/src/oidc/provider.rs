use obsidian_common::{CommonError, Result};
use openidconnect::core::{CoreAuthenticationFlow, CoreClient, CoreProviderMetadata, CoreUserInfoClaims};
use openidconnect::{
	AuthorizationCode, ClientId, ClientSecret, CsrfToken, IssuerUrl, Nonce, OAuth2TokenResponse, PkceCodeChallenge,
	PkceCodeVerifier, RedirectUrl, Scope, TokenResponse,
};

use super::http::send;
use super::{OidcCheck, OidcConfig};

/// The browser's trip to the provider: send it to `url`, and keep the rest to finish the sign-in.
pub(crate) struct Authorization {
	pub url: String,
	pub state: String,
	pub nonce: String,
	pub pkce_verifier: String,
}

/// Who the provider says signed in, after the ID token was verified.
#[derive(Debug, Clone, Default)]
pub struct SsoIdentity {
	pub issuer: String,
	pub subject: String,
	pub email: Option<String>,
	pub email_verified: bool,
	pub username: Option<String>,
	pub name: Option<String>,
}

fn upstream(context: &str, error: impl std::fmt::Display) -> CommonError {
	CommonError::Unavailable(format!("{context}: {error}"))
}

pub(crate) async fn discover(issuer: &str) -> Result<CoreProviderMetadata> {
	let issuer = IssuerUrl::new(issuer.to_owned()).map_err(|e| CommonError::Invalid(format!("the issuer URL is not valid: {e}")))?;
	CoreProviderMetadata::discover_async(issuer, &send)
		.await
		.map_err(|e| upstream("the provider's OpenID configuration could not be read", error_chain(&e)))
}

impl OidcCheck {
	pub(crate) fn from_metadata(metadata: &CoreProviderMetadata) -> Self {
		Self {
			issuer: metadata.issuer().to_string(),
			authorization_endpoint: metadata.authorization_endpoint().to_string(),
			token_endpoint: metadata.token_endpoint().map(ToString::to_string),
			userinfo_endpoint: metadata.userinfo_endpoint().map(ToString::to_string),
			scopes_supported: metadata
				.scopes_supported()
				.map(|scopes| scopes.iter().map(|scope| scope.to_string()).collect())
				.unwrap_or_default(),
		}
	}
}

fn client_parts(config: &OidcConfig, redirect_uri: &str) -> Result<(ClientId, Option<ClientSecret>, RedirectUrl)> {
	let redirect = RedirectUrl::new(redirect_uri.to_owned()).map_err(|e| CommonError::Invalid(format!("the callback URL is not valid: {e}")))?;
	Ok((ClientId::new(config.client_id.clone()), config.client_secret.clone().map(ClientSecret::new), redirect))
}

pub(crate) fn authorize(metadata: &CoreProviderMetadata, config: &OidcConfig, redirect_uri: &str) -> Result<Authorization> {
	let (id, secret, redirect) = client_parts(config, redirect_uri)?;
	let client = CoreClient::from_provider_metadata(metadata.clone(), id, secret).set_redirect_uri(redirect);
	let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
	let (url, state, nonce) = client
		.authorize_url(CoreAuthenticationFlow::AuthorizationCode, CsrfToken::new_random, Nonce::new_random)
		.add_scopes(config.scope_list().map(|scope| Scope::new(scope.to_owned())))
		.set_pkce_challenge(challenge)
		.url();
	Ok(Authorization {
		url: url.to_string(),
		state: state.secret().clone(),
		nonce: nonce.secret().clone(),
		pkce_verifier: verifier.secret().clone(),
	})
}

/// Trades the code for tokens, verifies the ID token and fills missing profile claims from the userinfo endpoint.
pub(crate) async fn identify(
	metadata: &CoreProviderMetadata,
	config: &OidcConfig,
	redirect_uri: &str,
	code: &str,
	pkce_verifier: &str,
	nonce: &str,
) -> Result<SsoIdentity> {
	let (id, secret, redirect) = client_parts(config, redirect_uri)?;
	let client = CoreClient::from_provider_metadata(metadata.clone(), id, secret).set_redirect_uri(redirect);
	let token = client
		.exchange_code(AuthorizationCode::new(code.to_owned()))
		.map_err(|e| upstream("the provider has no token endpoint", e))?
		.set_pkce_verifier(PkceCodeVerifier::new(pkce_verifier.to_owned()))
		.request_async(&send)
		.await
		.map_err(|e| upstream("the provider refused the sign-in code", error_chain(&e)))?;
	let id_token = token
		.id_token()
		.ok_or_else(|| upstream("the provider sent no ID token", "check that the client is an OpenID Connect client"))?;
	let claims = id_token
		.claims(&client.id_token_verifier(), &Nonce::new(nonce.to_owned()))
		.map_err(|e| upstream("the provider's ID token did not verify", e))?;
	let mut identity = SsoIdentity {
		issuer: claims.issuer().to_string(),
		subject: claims.subject().to_string(),
		email: claims.email().map(|email| email.to_string()),
		email_verified: claims.email_verified().unwrap_or(false),
		username: claims.preferred_username().map(|name| name.to_string()),
		name: claims.name().and_then(|name| name.get(None)).map(|name| name.to_string()),
	};
	if (identity.email.is_none() || identity.username.is_none())
		&& let Ok(request) = client.user_info(token.access_token().clone(), Some(claims.subject().clone()))
	{
		match request.request_async::<_, _, _>(&send).await {
			Ok(info) => fill_from_user_info(&mut identity, &info),
			Err(error) => tracing::debug!(error = %error_chain(&error), "the provider's userinfo endpoint failed"),
		}
	}
	Ok(identity)
}

fn fill_from_user_info(identity: &mut SsoIdentity, info: &CoreUserInfoClaims) {
	if identity.email.is_none()
		&& let Some(email) = info.email()
	{
		identity.email = Some(email.to_string());
		identity.email_verified = info.email_verified().unwrap_or(false);
	}
	if identity.username.is_none() {
		identity.username = info.preferred_username().map(|name| name.to_string());
	}
	if identity.name.is_none() {
		identity.name = info.name().and_then(|name| name.get(None)).map(|name| name.to_string());
	}
}

fn error_chain(error: &dyn std::error::Error) -> String {
	let mut message = error.to_string();
	let mut source = error.source();
	while let Some(cause) = source {
		message.push_str(": ");
		message.push_str(&cause.to_string());
		source = cause.source();
	}
	message
}
