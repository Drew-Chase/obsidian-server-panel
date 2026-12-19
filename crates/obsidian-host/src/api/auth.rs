use std::future::{Ready, ready};

use actix_web::dev::Payload;
use actix_web::http::header::AUTHORIZATION;
use actix_web::{FromRequest, HttpRequest, web};
use futures_util::future::LocalBoxFuture;

use super::ApiError;
use crate::host::Host;
use crate::registry::{Account, token_hash};

/// The billing token, kept only as its hash so comparisons take the same time whatever matches.
#[derive(Clone)]
pub struct ServiceToken(String);

impl ServiceToken {
	pub fn new(token: &str) -> Self {
		Self(token_hash(token))
	}

	fn matches(&self, presented: &str) -> bool {
		token_hash(presented) == self.0
	}
}

fn bearer(request: &HttpRequest) -> Option<&str> {
	let value = request.headers().get(AUTHORIZATION)?.to_str().ok()?;
	let (scheme, token) = value.split_once(' ')?;
	let token = token.trim();
	(scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

/// A request from billing.
pub struct ServiceAuth;

impl FromRequest for ServiceAuth {
	type Error = ApiError;
	type Future = Ready<Result<Self, ApiError>>;

	fn from_request(request: &HttpRequest, _: &mut Payload) -> Self::Future {
		let expected = request.app_data::<web::Data<ServiceToken>>();
		let ok = matches!((expected, bearer(request)), (Some(expected), Some(token)) if expected.matches(token));
		ready(if ok { Ok(Self) } else { Err(ApiError::Unauthorized) })
	}
}

/// The account whose panel token the request carries. The account never comes from the request itself.
pub struct PanelAccount(pub Account);

impl FromRequest for PanelAccount {
	type Error = ApiError;
	type Future = LocalBoxFuture<'static, Result<Self, ApiError>>;

	fn from_request(request: &HttpRequest, _: &mut Payload) -> Self::Future {
		let host = request.app_data::<web::Data<Host>>().cloned();
		let token = bearer(request).map(str::to_owned);
		Box::pin(async move {
			let (Some(host), Some(token)) = (host, token) else {
				return Err(ApiError::Unauthorized);
			};
			host.registry.account_for_token(&token).await?.map(Self).ok_or(ApiError::Unauthorized)
		})
	}
}
