use serde_json::json;

use super::*;

fn slug(name: &str) -> ServerSlug {
	ServerSlug::parse(name).unwrap()
}

fn route(name: &str, aliases: &[&str], port: u16) -> Route {
	Route {
		slug: slug(name),
		aliases: aliases.iter().map(|alias| slug(alias)).collect(),
		internal_port: port,
		proxy_protocol: false,
		sleeping: false,
	}
}

#[test]
fn wire_format_is_stable() {
	let set = RouteSet {
		routes: vec![Route { proxy_protocol: true, ..route("survival", &["smp"], 25570) }],
	};
	let expected = json!({
		"routes": [{
			"slug": "survival",
			"aliases": ["smp"],
			"internal_port": 25570,
			"proxy_protocol": true,
			"sleeping": false,
		}],
	});
	assert_eq!(serde_json::to_value(&set).unwrap(), expected);
	assert_eq!(serde_json::from_value::<RouteSet>(expected).unwrap(), set);
}

#[test]
fn optional_fields_default_and_unknown_fields_are_ignored() {
	let set: RouteSet = serde_json::from_value(json!({
		"routes": [{ "slug": "lobby", "internal_port": 25566, "added_later": 1 }],
		"revision": 7,
	}))
	.unwrap();
	assert_eq!(set.routes, vec![route("lobby", &[], 25566)]);
}

#[test]
fn rejects_invalid_slugs_on_the_wire() {
	let result = serde_json::from_value::<RouteSet>(json!({ "routes": [{ "slug": "Lobby", "internal_port": 1 }] }));
	assert!(result.is_err());
}

#[test]
fn validates_the_set() {
	let ok = RouteSet { routes: vec![route("survival", &["smp"], 25570), route("creative", &[], 25571)] };
	assert_eq!(ok.validate(), Ok(()));

	let alias_clash = RouteSet { routes: vec![route("survival", &["creative"], 25570), route("creative", &[], 25571)] };
	assert_eq!(alias_clash.validate(), Err(RouteSetError::DuplicateName(slug("creative"))));

	let self_alias = RouteSet { routes: vec![route("survival", &["survival"], 25570)] };
	assert_eq!(self_alias.validate(), Err(RouteSetError::DuplicateName(slug("survival"))));

	let no_port = RouteSet { routes: vec![route("survival", &[], 0)] };
	assert_eq!(no_port.validate(), Err(RouteSetError::NoPort(slug("survival"))));

	let aliases: Vec<String> = (0..=MAX_ALIASES).map(|n| format!("old-{n}")).collect();
	let aliases: Vec<&str> = aliases.iter().map(String::as_str).collect();
	let many_aliases = RouteSet { routes: vec![route("survival", &aliases, 25570)] };
	assert_eq!(many_aliases.validate(), Err(RouteSetError::TooManyAliases(slug("survival"))));

	let many_routes = RouteSet { routes: (0..=MAX_ROUTES).map(|n| route(&format!("s{n}"), &[], 25570)).collect() };
	assert_eq!(many_routes.validate(), Err(RouteSetError::TooManyRoutes));

	assert_eq!(RouteSet::default().validate(), Ok(()));
}

#[test]
fn finds_by_slug_or_alias() {
	let set = RouteSet { routes: vec![route("survival", &["smp"], 25570), route("creative", &[], 25571)] };
	assert_eq!(set.find("survival").map(|route| route.internal_port), Some(25570));
	assert_eq!(set.find("smp").map(|route| route.internal_port), Some(25570));
	assert_eq!(set.find("creative").map(|route| route.internal_port), Some(25571));
	assert!(set.find("lobby").is_none());
}

#[test]
fn status_report_round_trips_and_tolerates_new_states() {
	let report: RouteStatusReport = serde_json::from_value(json!({
		"routes": [
			{ "slug": "survival", "state": "routed" },
			{ "slug": "creative", "state": "asleep" },
			{ "slug": "lobby", "state": "not_routed", "reason": "port in use" },
			{ "slug": "hub", "state": "draining" },
		],
	}))
	.unwrap();
	assert_eq!(report.state_of("survival"), RouteState::Routed);
	assert_eq!(report.state_of("creative"), RouteState::Asleep);
	assert_eq!(report.state_of("lobby"), RouteState::NotRouted);
	assert_eq!(report.state_of("hub"), RouteState::Unknown);
	assert_eq!(report.state_of("missing"), RouteState::NotRouted);
	assert_eq!(report.routes[2].reason.as_deref(), Some("port in use"));
	let serialized = serde_json::to_value(&report.routes[0]).unwrap();
	assert_eq!(serialized, json!({ "slug": "survival", "state": "routed" }));
}
