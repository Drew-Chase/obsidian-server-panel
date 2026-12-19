use utoipa::OpenApi;

use super::*;

#[derive(OpenApi)]
#[openapi(components(schemas(
	AccountInfo,
	AccountLimits,
	AccountSlug,
	AccountSpec,
	AdminSpec,
	Domain,
	PortProtocol,
	PortPurpose,
	PublishedPort,
	Route,
	RouteSet,
	RouteState,
	RouteStatus,
	RouteStatusReport,
	ServerSlug,
	Tier,
)))]
struct Contract;

#[test]
fn schemas_describe_the_wire_format() {
	let spec = serde_json::to_value(Contract::openapi()).unwrap();
	let schemas = &spec["components"]["schemas"];
	assert_eq!(schemas["ServerSlug"]["type"], "string");
	assert_eq!(schemas["Domain"]["type"], "string");
	assert_eq!(schemas["AdminSpec"]["properties"]["password"]["format"], "password");
	let route = &schemas["Route"];
	let required: Vec<_> = route["required"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
	assert_eq!(required, ["slug", "internal_port"]);
	let states: Vec<_> = schemas["RouteState"]["enum"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
	assert!(states.contains(&"not_routed"), "{states:?}");
}

#[test]
fn names_the_account_container() {
	assert_eq!(container_name(&AccountSlug::parse("drew").unwrap()), "acct-drew");
}
