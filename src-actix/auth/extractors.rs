use std::future::Future;
use std::net::IpAddr;
use std::ops::Deref;
use std::pin::Pin;

use actix_web::http::header::AUTHORIZATION;
use actix_web::{FromRequest, HttpRequest, web, dev::Payload};
use obsidian_activity::{Actor, Source};
use obsidian_common::CommonError;

use super::scope::limited_token_allowed;
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::support::client_ip;
use crate::state::AppState;

const SESSION_COOKIE: &str = "obsidian_session";
const BEARER_PREFIX: &str = "Bearer ";

type Authenticating<T> = Pin<Box<dyn Future<Output = ApiResult<T>>>>;

pub struct AuthUser {
	user: obsidian_auth::AuthUser,
	source: Source,
	ip: Option<String>,
}

pub struct AdminUser(pub obsidian_auth::AuthUser);

/// A signed-in user who may still owe two-factor enrolment. Only the routes needed to enrol or sign out take it.
pub struct EnrollingUser(pub obsidian_auth::AuthUser);

impl Deref for AuthUser {
	type Target = obsidian_auth::AuthUser;

	fn deref(&self) -> &Self::Target {
		&self.user
	}
}

impl AuthUser {
	pub fn into_inner(self) -> obsidian_auth::AuthUser {
		self.user
	}

	pub fn actor(&self) -> Actor {
		Actor::user(self.user.id, self.user.username.clone(), self.source, self.ip.clone())
	}
}

impl Deref for AdminUser {
	type Target = obsidian_auth::AuthUser;

	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

impl Deref for EnrollingUser {
	type Target = obsidian_auth::AuthUser;

	fn deref(&self) -> &Self::Target {
		&self.0
	}
}

impl FromRequest for EnrollingUser {
	type Error = ApiError;
	type Future = Authenticating<Self>;

	fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
		let user = authenticate(req);
		Box::pin(async move { user.await.map(Self) })
	}
}

impl FromRequest for AuthUser {
	type Error = ApiError;
	type Future = Authenticating<Self>;

	fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
		let user = authenticate(req);
		let source = match credential(req) {
			Some(Credential::ApiToken { .. }) => Source::Api,
			_ => Source::Panel,
		};
		let ip = client_ip(req).map(|ip| ip.to_string());
		Box::pin(async move { user.await.and_then(enrolled).map(|user| Self { user, source, ip }) })
	}
}

impl FromRequest for AdminUser {
	type Error = ApiError;
	type Future = Authenticating<Self>;

	fn from_request(req: &HttpRequest, _: &mut Payload) -> Self::Future {
		let user = authenticate(req);
		Box::pin(async move {
			let user = enrolled(user.await?)?;
			if user.is_admin {
				Ok(Self(user))
			} else {
				Err(CommonError::Forbidden("administrator access required".into()).into())
			}
		})
	}
}

#[derive(Clone)]
pub enum Credential {
	ApiToken { token: String, ip: Option<IpAddr> },
	Session(String),
}

pub fn credential(req: &HttpRequest) -> Option<Credential> {
	let bearer = req
		.headers()
		.get(AUTHORIZATION)
		.and_then(|value| value.to_str().ok())
		.and_then(|value| value.strip_prefix(BEARER_PREFIX));
	match bearer {
		Some(token) => Some(Credential::ApiToken { token: token.trim().to_owned(), ip: client_ip(req) }),
		None => req.cookie(SESSION_COOKIE).map(|cookie| Credential::Session(cookie.value().to_owned())),
	}
}

fn authenticate(req: &HttpRequest) -> Authenticating<obsidian_auth::AuthUser> {
	let state = req.app_data::<web::Data<AppState>>().cloned();
	let credential = credential(req);
	let route_open_to_limited_tokens = limited_token_allowed(req);
	Box::pin(async move {
		let state = state.ok_or_else(|| CommonError::Other("application state is not registered".into()))?;
		let user = credential.ok_or(ApiError::Unauthorized)?.resolve(&state).await?;
		let user = user.ok_or(ApiError::Unauthorized)?;
		if user.is_limited() && !route_open_to_limited_tokens {
			return Err(CommonError::Forbidden(
				"this API token is limited to certain servers or permissions and can't use this route".into(),
			)
			.into());
		}
		Ok(user)
	})
}

impl Credential {
	pub async fn resolve(&self, state: &AppState) -> ApiResult<Option<obsidian_auth::AuthUser>> {
		let user = match self {
			Self::ApiToken { token, ip } => state.auth.user_for_api_token(token, *ip).await?,
			Self::Session(token) => state.auth.user_for_session(token).await?,
		};
		Ok(user)
	}
}

fn enrolled(user: obsidian_auth::AuthUser) -> ApiResult<obsidian_auth::AuthUser> {
	if user.two_factor_pending { Err(ApiError::TwoFactorSetupRequired) } else { Ok(user) }
}
