use std::net::{Ipv4Addr, SocketAddr, TcpListener};

use actix_web::http::header::LOCATION;
use actix_web::{App, HttpResponse, HttpServer, middleware, web};
use futures_util::StreamExt;
use rustls_acme::CertCache;
use rustls_acme::acme::LETS_ENCRYPT_STAGING_DIRECTORY;
use rustls_acme::caches::DirCache;

use super::redirect::{HttpsRedirect, plain_http};
use super::settings::AcmeSettings;
use super::status::CertState;
use super::*;
use crate::config::Config;

const DOMAIN: &str = "panel.example.com";

fn certificate() -> (String, Vec<u8>) {
	let key = rcgen::KeyPair::generate().expect("key");
	let cert = rcgen::CertificateParams::new(vec![DOMAIN.to_owned()]).expect("params").self_signed(&key).expect("cert");
	(cert.pem(), format!("{}\n{}", key.serialize_pem(), cert.pem()).into_bytes())
}

fn local() -> (TcpListener, SocketAddr) {
	let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
	let addr = listener.local_addr().expect("address");
	(listener, addr)
}

/// Serves a stored certificate over TLS and redirects the plain port, without contacting Let's Encrypt.
#[actix_web::test]
async fn serves_the_stored_certificate_and_redirects_plain_http() {
	let dir = tempfile::tempdir().expect("tempdir");
	let acme = AcmeSettings { domain: vec![DOMAIN.to_owned()], email: None, staging: true };
	let (cert_pem, bundle) = certificate();
	DirCache::new(dir.path().to_owned())
		.store_cert(&acme.domain, LETS_ENCRYPT_STAGING_DIRECTORY, &bundle)
		.await
		.expect("store");

	let (tls_socket, tls_addr) = local();
	let (plain_socket, plain_addr) = local();
	let config = Config { acme: Some(acme.clone()), https_port: Some(tls_addr.port()), ..Config::default() };
	let status = HttpsStatus::new(&config);
	let TlsListener { config: tls, renewals, .. } = listener(&acme, tls_addr.port(), dir.path().to_owned(), status.clone()).expect("listener");
	let Renewals(mut renewals) = renewals;
	assert!(matches!(renewals.next().await, Some(Ok(EventOk::DeployedCachedCert))));
	let view = status.view();
	assert_eq!(view.state, Some(CertState::Active));
	assert!(view.issuer.is_some_and(|issuer| issuer.contains("rcgen")));

	let redirect = web::Data::new(HttpsRedirect::from_config(&config).expect("redirect"));
	let server = HttpServer::new(move || {
		App::new()
			.app_data(redirect.clone())
			.wrap(middleware::from_fn(plain_http))
			.route("/hello", web::get().to(|| async { HttpResponse::Ok().body("hello") }))
	})
	.workers(1)
	.listen(plain_socket)
	.expect("plain listener")
	.listen_rustls_0_23(tls_socket, tls)
	.expect("tls listener")
	.run();
	let handle = server.handle();
	actix_web::rt::spawn(server);

	let client = reqwest::Client::builder()
		.no_proxy()
		.add_root_certificate(reqwest::Certificate::from_pem(cert_pem.as_bytes()).expect("root"))
		.resolve(DOMAIN, tls_addr)
		.redirect(reqwest::redirect::Policy::none())
		.build()
		.expect("client");
	let secure = client.get(format!("https://{DOMAIN}:{}/hello", tls_addr.port())).send().await.expect("https request");
	assert_eq!(secure.version(), reqwest::Version::HTTP_2);
	assert_eq!(secure.text().await.expect("body"), "hello");

	let plain = client.get(format!("http://{plain_addr}/hello?x=1")).send().await.expect("http request");
	assert_eq!(plain.status(), reqwest::StatusCode::PERMANENT_REDIRECT);
	let location = plain.headers().get(LOCATION.as_str()).and_then(|value| value.to_str().ok());
	assert_eq!(location, Some(format!("https://{DOMAIN}:{}/hello?x=1", tls_addr.port())).as_deref());
	handle.stop(false).await;
}
