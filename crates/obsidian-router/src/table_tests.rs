use std::net::Ipv4Addr;

use obsidian_hosting_api::{Route, ServerSlug};

use super::*;

const IP: IpAddr = IpAddr::V4(Ipv4Addr::new(172, 30, 0, 5));

fn route(name: &str, aliases: &[&str], port: u16, proxy_protocol: bool) -> Route {
	Route {
		slug: ServerSlug::parse(name).unwrap(),
		aliases: aliases.iter().map(|alias| ServerSlug::parse(alias).unwrap()).collect(),
		internal_port: port,
		proxy_protocol,
		sleeping: false,
	}
}

fn table() -> RouteTable {
	let domain = Domain::parse("Example.COM").unwrap();
	let account = AccountSlug::parse("drew").unwrap();
	let routes = RouteSet { routes: vec![route("survival", &["smp", "old"], 25570, true), route("creative", &[], 25571, false)] };
	let mut builder = RouteTable::builder();
	builder.account(&domain, &account, IP, &routes);
	builder.build()
}

#[test]
fn accounts_expand_to_panel_server_and_alias_hosts() {
	let table = table();
	assert_eq!(table.panel("drew.example.com"), Some(SocketAddr::new(IP, CONTAINER_PANEL_PORT)));
	let survival = JavaBackend { addr: SocketAddr::new(IP, 25570), proxy_protocol: true };
	for host in ["survival.drew.example.com", "smp.drew.example.com", "old.drew.example.com"] {
		assert_eq!(table.java(host), Some(survival), "{host}");
	}
	assert_eq!(table.java("creative.drew.example.com").map(|backend| backend.addr.port()), Some(25571));
	assert_eq!(table.java_hosts(), 4);
	assert_eq!(table.panel_hosts(), 1);
}

#[test]
fn lookups_ignore_case_and_one_trailing_dot() {
	let table = table();
	assert!(table.java("SURVIVAL.Drew.Example.com.").is_some());
	assert!(table.panel("drew.example.com.").is_some());
	assert!(table.java("survival.drew.example.com..").is_none());
}

#[test]
fn panels_and_servers_do_not_cross() {
	let table = table();
	assert!(table.java("drew.example.com").is_none());
	assert!(table.panel("survival.drew.example.com").is_none());
	assert!(table.java("survival.other.example.com").is_none());
}

#[test]
fn invalid_names_are_skipped() {
	let mut builder = RouteTable::builder();
	let backend = JavaBackend { addr: SocketAddr::new(IP, 25565), proxy_protocol: false };
	builder.java("", backend).java(&"a".repeat(254), backend).java("ok.example.com", backend);
	assert_eq!(builder.build().java_hosts(), 1);
}

#[test]
fn a_swap_replaces_the_whole_table() {
	let routes = Routes::new(table());
	let before = routes.load();
	routes.store(RouteTable::default());
	assert!(routes.load().java("survival.drew.example.com").is_none());
	assert!(before.java("survival.drew.example.com").is_some());
}
