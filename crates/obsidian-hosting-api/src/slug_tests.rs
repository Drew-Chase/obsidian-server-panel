use super::*;

#[test]
fn accepts_dns_labels() {
	for name in ["a", "survival", "smp-2", "0", "123", "a-b-c", "abc--def", &"x".repeat(MAX_SLUG_LEN)] {
		assert_eq!(ServerSlug::parse(name).unwrap().as_str(), name);
	}
	assert!(AccountSlug::parse(&"x".repeat(MAX_ACCOUNT_SLUG_LEN)).is_ok());
}

#[test]
fn rejects_bad_syntax() {
	assert_eq!(ServerSlug::parse(""), Err(SlugError::Empty));
	assert_eq!(ServerSlug::parse(&"x".repeat(MAX_SLUG_LEN + 1)), Err(SlugError::TooLong(MAX_SLUG_LEN)));
	assert_eq!(
		AccountSlug::parse(&"x".repeat(MAX_ACCOUNT_SLUG_LEN + 1)),
		Err(SlugError::TooLong(MAX_ACCOUNT_SLUG_LEN))
	);
	assert_eq!(ServerSlug::parse("Survival"), Err(SlugError::InvalidChar('S')));
	assert_eq!(ServerSlug::parse("my_server"), Err(SlugError::InvalidChar('_')));
	assert_eq!(ServerSlug::parse("a.b"), Err(SlugError::InvalidChar('.')));
	assert_eq!(ServerSlug::parse("café"), Err(SlugError::InvalidChar('é')));
	assert_eq!(ServerSlug::parse("my server"), Err(SlugError::InvalidChar(' ')));
	assert_eq!(ServerSlug::parse("-smp"), Err(SlugError::EdgeHyphen));
	assert_eq!(ServerSlug::parse("smp-"), Err(SlugError::EdgeHyphen));
	assert_eq!(ServerSlug::parse("-"), Err(SlugError::EdgeHyphen));
	assert_eq!(ServerSlug::parse("xn--nxa"), Err(SlugError::ReservedHyphens));
	assert_eq!(ServerSlug::parse("ab--cd"), Err(SlugError::ReservedHyphens));
}

#[test]
fn account_container_name_is_one_label() {
	let longest = AccountSlug::parse(&"x".repeat(MAX_ACCOUNT_SLUG_LEN)).unwrap();
	assert_eq!(crate::container_name(&longest).len(), MAX_SLUG_LEN);
}

#[test]
fn reserved_names_depend_on_the_kind() {
	for name in ["www", "api", "panel", "admin", "mail", "status", "play", "mc"] {
		assert_eq!(AccountSlug::parse_new(name), Err(SlugError::Reserved(name.to_owned())), "{name}");
	}
	assert!(ServerSlug::parse_new("play").is_ok());
	assert!(ServerSlug::parse_new("admin").is_ok());
	assert_eq!(ServerSlug::parse_new("www"), Err(SlugError::Reserved("www".to_owned())));
	assert!(AccountSlug::parse_new("drew").is_ok());
	assert!(AccountSlug::parse_new("www2").is_ok());
}

#[test]
fn reserved_lists_are_sorted_unique_and_valid() {
	for list in [ACCOUNT_RESERVED, SERVER_RESERVED] {
		assert!(list.windows(2).all(|pair| pair[0] < pair[1]), "{list:?}");
		for name in list {
			assert!(check_syntax(name, MAX_ACCOUNT_SLUG_LEN).is_ok(), "{name}");
		}
	}
}

#[test]
fn refuses_abusive_names() {
	for name in ["fuck-you", "shitserver", "porn", "pr0n", "f-u-c-k", "nazi"] {
		assert_eq!(ServerSlug::parse_new(name), Err(SlugError::Abusive), "{name}");
		assert_eq!(AccountSlug::parse_new(name), Err(SlugError::Abusive), "{name}");
	}
}

#[test]
fn keeps_innocent_names_with_rude_substrings() {
	for name in ["hellcraft", "assassin", "classic", "scunthorpe", "cockatoo", "dickens", "skyblock", "therapist", "grape", "drape"] {
		assert!(ServerSlug::parse_new(name).is_ok(), "{name}");
	}
}

#[test]
fn allows_identity_words_but_still_checks_the_rest() {
	for name in ["queer-smp", "lesbiancraft", "bisexual", "gay-gamers", "trans-rights", "homosexual-hangout"] {
		assert!(ServerSlug::parse_new(name).is_ok(), "{name}");
		assert!(AccountSlug::parse_new(name).is_ok(), "{name}");
	}
	for name in ["queer-porn", "lesbianporn", "queerfuck"] {
		assert_eq!(ServerSlug::parse_new(name), Err(SlugError::Abusive), "{name}");
	}
}

#[test]
fn deserialising_checks_syntax_but_not_policy() {
	let slug: AccountSlug = serde_json::from_str("\"www\"").unwrap();
	assert_eq!(slug.as_str(), "www");
	assert!(serde_json::from_str::<ServerSlug>("\"Bad Name\"").is_err());
	assert!(serde_json::from_str::<ServerSlug>("\"\"").is_err());
	assert_eq!(serde_json::to_string(&slug).unwrap(), "\"www\"");
}

#[test]
fn suggests_from_display_names() {
	let suggest = |name: &str| ServerSlug::suggest(name).map(String::from);
	assert_eq!(suggest("My Survival Server!").as_deref(), Some("my-survival-server"));
	assert_eq!(suggest("  SkyBlock  2  ").as_deref(), Some("skyblock-2"));
	assert_eq!(suggest("Café Über").as_deref(), Some("cafe-uber"));
	assert_eq!(suggest("snake_case_name").as_deref(), Some("snake-case-name"));
	assert_eq!(suggest("!!!"), None);
	assert_eq!(suggest(""), None);
	let long = ServerSlug::suggest(&"word ".repeat(40)).unwrap();
	assert!(long.as_str().len() <= MAX_SLUG_LEN);
	assert!(!long.as_str().ends_with('-'));
	let account = AccountSlug::suggest(&"a".repeat(100)).unwrap();
	assert_eq!(account.as_str().len(), MAX_ACCOUNT_SLUG_LEN);
}

#[test]
fn suffixes_stay_within_the_limit() {
	let short = ServerSlug::parse("survival").unwrap();
	assert_eq!(short.with_suffix(2).as_str(), "survival-2");
	let full = ServerSlug::parse(&"x".repeat(MAX_SLUG_LEN)).unwrap();
	let suffixed = full.with_suffix(12);
	assert_eq!(suffixed.as_str().len(), MAX_SLUG_LEN);
	assert!(suffixed.as_str().ends_with("x-12"));
	let hyphen_at_cut = ServerSlug::parse(&format!("{}-{}", "a".repeat(60), "bb")).unwrap();
	assert_eq!(hyphen_at_cut.with_suffix(7).as_str(), format!("{}-7", "a".repeat(60)));
	assert!(ServerSlug::parse(full.with_suffix(u32::MAX).as_str()).is_ok());
}

#[test]
fn looks_up_by_str() {
	let mut set = std::collections::HashSet::new();
	set.insert(ServerSlug::parse("lobby").unwrap());
	assert!(set.contains("lobby"));
	assert_eq!("lobby".parse::<ServerSlug>().unwrap().to_string(), "lobby");
}
