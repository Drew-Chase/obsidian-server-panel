use std::future::Future;
use std::pin::Pin;

use actix_web::{FromRequest, HttpRequest, dev::Payload, web};
use obsidian_activity::{Actor, Source};
use obsidian_auth::ServiceClient;
use obsidian_common::{CommonError, UserId};

use super::extractors::{AuthUser, Credential, credential};
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::support::client_ip;
use crate::state::AppState;

/// Who may call the provisioning API: an administrator, or a billing system holding a service token.
pub enum Provisioner {
	Admin(AuthUser),
	Service { client: ServiceClient, ip: Option<String> },
}

impl Provisioner {
	/// Names the caller in security events and notifications.
	pub fn label(&self) -> String {
		match self {
			Self::Admin(user) => user.username.clone(),
			Self::Service { client, .. } => client.label(),
		}
	}

	pub fn user_id(&self) -> Option<UserId> {
		match self {
			Self::Admin(user) => Some(user.id),
			Self::Service { .. } => None,
		}
	}

	pub fn actor(&self) -> Actor {
		match self {
			Self::Admin(user) => user.actor(),
			Self::Service { client, ip } => {
				Actor { user_id: None, username: Some(client.label()), source: Source::Api, ip: ip.clone() }
			}
		}
	}
}

impl FromRequest for Provisioner {
	type Error = ApiError;
	type Future = Pin<Box<dyn Future<Output = ApiResult<Self>>>>;

	fn from_request(req: &HttpRequest, payload: &mut Payload) -> Self::Future {
		let state = req.app_data::<web::Data<AppState>>().cloned();
		let bearer = match credential(req) {
			Some(Credential::ApiToken { token, .. }) => Some(token),
			_ => None,
		};
		let ip = client_ip(req).map(|ip| ip.to_string());
		let admin = AuthUser::from_request(req, payload);
		Box::pin(async move {
			let state = state.ok_or_else(|| CommonError::Other("application state is not registered".into()))?;
			if let Some(token) = bearer
				&& let Some(client) = state.auth.service_for_token(&token).await?
			{
				return Ok(Self::Service { client, ip });
			}
			let user = admin.await?;
			if !user.is_admin {
				return Err(CommonError::Forbidden("administrator access or a service token is required".into()).into());
			}
			Ok(Self::Admin(user))
		})
	}
}
