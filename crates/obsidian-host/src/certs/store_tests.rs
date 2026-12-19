use rcgen::{CertificateParams, KeyPair};

use super::*;

fn names() -> Vec<String> {
	vec!["example.com".to_owned(), "*.example.com".to_owned()]
}

fn issue(names: Vec<String>, year: i32) -> (String, String) {
	let key = KeyPair::generate().unwrap();
	let mut params = CertificateParams::new(names).unwrap();
	params.not_after = rcgen::date_time_ymd(year, 1, 1);
	(params.self_signed(&key).unwrap().pem(), key.serialize_pem())
}

#[test]
fn installs_loads_and_reads_names_and_expiry() {
	let dir = tempfile::tempdir().unwrap();
	let store = CertStore::new(dir.path().join("tls"), CertResolver::default());
	assert!(store.load().is_none());
	let (chain, key) = issue(names(), 2031);
	let info = store.install(&chain, &key).unwrap();
	assert!(store.resolver().current().is_some());
	assert!(info.covers(&names()));
	assert!(!info.covers(&["other.org".to_owned()]));
	assert_eq!(info.not_after, 1_924_992_000);
	assert!(!info.expires_within(1_900_000_000, 30 * 86_400));
	assert!(info.expires_within(1_923_000_000, 30 * 86_400));

	let fresh = CertStore::new(dir.path().join("tls"), CertResolver::default());
	assert_eq!(fresh.load(), Some(info));
	assert!(fresh.resolver().current().is_some());
	assert!(fresh.modified().is_some());
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		assert_eq!(std::fs::metadata(store.key_path()).unwrap().permissions().mode() & 0o777, 0o600);
	}
}

#[test]
fn a_key_from_another_certificate_is_refused() {
	let dir = tempfile::tempdir().unwrap();
	let store = CertStore::new(dir.path().to_path_buf(), CertResolver::default());
	let (chain, _) = issue(names(), 2031);
	let (_, other_key) = issue(names(), 2031);
	assert!(store.install(&chain, &other_key).is_err());
	assert!(store.resolver().current().is_none());
	assert!(!store.chain_path().exists());
}

#[test]
fn self_signed_covers_the_names_without_touching_disk() {
	let dir = tempfile::tempdir().unwrap();
	let store = CertStore::new(dir.path().join("tls"), CertResolver::default());
	let info = store.self_signed(&names()).unwrap();
	assert!(info.covers(&names()));
	assert!(store.resolver().current().is_some());
	assert!(!store.dir().exists());
}
