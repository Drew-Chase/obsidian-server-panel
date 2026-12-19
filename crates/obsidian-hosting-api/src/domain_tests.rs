use super::*;

fn domain() -> Domain {
	Domain::parse("example.com").unwrap()
}

fn account(name: &str) -> AccountSlug {
	AccountSlug::parse(name).unwrap()
}

fn server(name: &str) -> ServerSlug {
	ServerSlug::parse(name).unwrap()
}

#[test]
fn normalises_the_domain() {
	assert_eq!(Domain::parse(" Play.Example.COM. ").unwrap().as_str(), "play.example.com");
	assert_eq!(Domain::parse("xn--bcher-kva.example").unwrap().as_str(), "xn--bcher-kva.example");
	let parsed: Domain = serde_json::from_str("\"Example.com\"").unwrap();
	assert_eq!(serde_json::to_string(&parsed).unwrap(), "\"example.com\"");
}

#[test]
fn rejects_bad_domains() {
	assert_eq!(Domain::parse(""), Err(DomainError::Empty));
	assert_eq!(Domain::parse("."), Err(DomainError::Empty));
	assert_eq!(Domain::parse("localhost"), Err(DomainError::SingleLabel));
	assert_eq!(Domain::parse("10.0.0.1"), Err(DomainError::NumericTld));
	assert!(matches!(Domain::parse("a..com"), Err(DomainError::Label { source: SlugError::Empty, .. })));
	assert!(matches!(Domain::parse("-a.com"), Err(DomainError::Label { source: SlugError::EdgeHyphen, .. })));
	assert!(matches!(Domain::parse("a_b.com"), Err(DomainError::Label { source: SlugError::InvalidChar('_'), .. })));
	assert!(matches!(Domain::parse("*.example.com"), Err(DomainError::Label { .. })));
	let long = format!("{}.com", ["a".repeat(60), "b".repeat(60), "c".repeat(10)].join("."));
	assert_eq!(Domain::parse(&long), Err(DomainError::TooLong));
	assert!(serde_json::from_str::<Domain>("\"nodots\"").is_err());
}

#[test]
fn longest_names_stay_valid_host_names() {
	let label = "d".repeat(MAX_SLUG_LEN);
	let tld = "e".repeat(MAX_DOMAIN_LEN - 2 * (MAX_SLUG_LEN + 1));
	let longest = Domain::parse(&format!("{label}.{label}.{tld}")).unwrap();
	assert_eq!(longest.as_str().len(), MAX_DOMAIN_LEN);
	let host = longest.server_host(&server(&"s".repeat(MAX_SLUG_LEN)), &account(&"a".repeat(MAX_ACCOUNT_SLUG_LEN)));
	assert_eq!(host.len(), MAX_HOST_LEN);
	assert!(longest.resolve(&host).is_some());
}

#[test]
fn builds_host_names() {
	let domain = domain();
	assert_eq!(domain.panel_host(&account("drew")), "drew.example.com");
	assert_eq!(domain.server_host(&server("survival"), &account("drew")), "survival.drew.example.com");
	assert_eq!(domain.account_record_names(&account("drew")), ["drew.example.com".to_owned(), "*.drew.example.com".to_owned()]);
	assert_eq!(domain.certificate_names(), ["example.com".to_owned(), "*.example.com".to_owned()]);
	assert_eq!(domain.acme_challenge_name(), "_acme-challenge.example.com");
}

#[test]
fn resolves_panel_and_server_hosts() {
	let domain = domain();
	assert_eq!(domain.resolve("drew.example.com"), Some(HostTarget::Panel { account: account("drew") }));
	assert_eq!(
		domain.resolve("Survival.Drew.Example.Com."),
		Some(HostTarget::Server { account: account("drew"), server: server("survival") })
	);
}

#[test]
fn refuses_hosts_it_does_not_serve() {
	let domain = domain();
	for host in [
		"example.com",
		".example.com",
		"drewexample.com",
		"drew.example.org",
		"a.b.drew.example.com",
		"drew.example.com:443",
		"under_score.example.com",
		"*.drew.example.com",
		"xn--nxa.example.com",
		"",
	] {
		assert_eq!(domain.resolve(host), None, "{host}");
	}
	let too_long = format!("{}.example.com", "a.".repeat(130));
	assert_eq!(domain.resolve(&too_long), None);
}

#[test]
fn resolves_under_a_subdomain() {
	let domain = Domain::parse("mc.example.com").unwrap();
	assert_eq!(
		domain.resolve("lobby.drew.mc.example.com"),
		Some(HostTarget::Server { account: account("drew"), server: server("lobby") })
	);
	assert_eq!(domain.resolve("drew.example.com"), None);
}
