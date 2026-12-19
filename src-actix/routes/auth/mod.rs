pub mod login;
pub mod passkey;
pub mod recovery;
pub mod sso;
pub mod support;

use std::net::IpAddr;

use actix_governor::governor::middleware::NoOpMiddleware;
use actix_governor::{Governor, GovernorConfigBuilder, KeyExtractor, SimpleKeyExtractionError};
use actix_web::dev::ServiceRequest;
use actix_web::web;
use support::client_ip;

use crate::auth::bucket;

const RECOVERY_SECS_PER_REQUEST: u64 = 60;
const RECOVERY_BURST: u32 = 5;
const PASSKEY_PROMPT_SECS_PER_REQUEST: u64 = 2;
const PASSKEY_PROMPT_BURST: u32 = 10;
const SSO_START_SECS_PER_REQUEST: u64 = 2;
const SSO_START_BURST: u32 = 10;

/// Per-client-IP limiter for endpoints that accept unauthenticated guesses. Honours trusted reverse proxies.
pub fn rate_limit(seconds_per_request: u64, burst: u32) -> Governor<ClientIpKeyExtractor, NoOpMiddleware> {
	let config = GovernorConfigBuilder::default()
		.seconds_per_request(seconds_per_request)
		.burst_size(burst)
		.key_extractor(ClientIpKeyExtractor)
		.finish()
		.expect("rate limit configuration is valid");
	Governor::new(&config)
}

#[derive(Clone)]
pub struct ClientIpKeyExtractor;

impl KeyExtractor for ClientIpKeyExtractor {
	type Key = IpAddr;
	type KeyExtractionError = SimpleKeyExtractionError<&'static str>;

	fn extract(&self, req: &ServiceRequest) -> Result<Self::Key, Self::KeyExtractionError> {
		client_ip(req.request())
			.map(bucket)
			.ok_or_else(|| SimpleKeyExtractionError::new("could not determine the client address"))
	}
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(web::resource("/auth/login").route(web::post().to(login::login)))
	.service(web::resource("/auth/logout").route(web::post().to(login::logout)))
	.service(web::resource("/auth/me").route(web::get().to(login::me)))
	.service(
		web::resource("/auth/passkey/options")
			.wrap(rate_limit(PASSKEY_PROMPT_SECS_PER_REQUEST, PASSKEY_PROMPT_BURST))
			.route(web::post().to(passkey::sign_in_options)),
	)
	.service(web::resource("/auth/passkey").route(web::post().to(passkey::sign_in)))
	.service(
		web::resource("/auth/oidc/start")
			.wrap(rate_limit(SSO_START_SECS_PER_REQUEST, SSO_START_BURST))
			.route(web::get().to(sso::start)),
	)
	.service(web::resource("/auth/oidc/callback").route(web::get().to(sso::callback)))
	.service(
		web::resource("/auth/forgot-password")
			.wrap(rate_limit(RECOVERY_SECS_PER_REQUEST, RECOVERY_BURST))
			.route(web::post().to(recovery::forgot_password)),
	)
	.service(web::resource("/auth/reset-password").route(web::post().to(recovery::reset_password)));
}
