use std::net::SocketAddr;
use std::time::Duration;

use obsidian_router::{JavaBackend, Limits, MinecraftConfig, MinecraftRouter, RouteTable, Routes};
use ppp::v2::{Addresses, Header};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(5);
const PROTOCOL: i32 = 769;

fn put_varint(out: &mut Vec<u8>, value: i32) {
	let mut value = value as u32;
	loop {
		let byte = (value & 0x7F) as u8;
		value >>= 7;
		if value == 0 {
			out.push(byte);
			return;
		}
		out.push(byte | 0x80);
	}
}

fn packet(id: i32, payload: &[u8]) -> Vec<u8> {
	let mut body = Vec::new();
	put_varint(&mut body, id);
	body.extend_from_slice(payload);
	let mut framed = Vec::new();
	put_varint(&mut framed, body.len() as i32);
	framed.extend(body);
	framed
}

fn handshake(host: &str, next: i32) -> Vec<u8> {
	let mut payload = Vec::new();
	put_varint(&mut payload, PROTOCOL);
	put_varint(&mut payload, host.len() as i32);
	payload.extend_from_slice(host.as_bytes());
	payload.extend_from_slice(&25565u16.to_be_bytes());
	put_varint(&mut payload, next);
	packet(0x00, &payload)
}

fn login_start(name: &str) -> Vec<u8> {
	let mut payload = vec![name.len() as u8];
	payload.extend_from_slice(name.as_bytes());
	payload.extend_from_slice(&[0x11; 16]);
	packet(0x00, &payload)
}

async fn read_varint(stream: &mut TcpStream) -> i32 {
	let mut value = 0u32;
	for index in 0..5 {
		let byte = stream.read_u8().await.unwrap();
		value |= u32::from(byte & 0x7F) << (7 * index);
		if byte & 0x80 == 0 {
			break;
		}
	}
	value as i32
}

async fn read_packet(stream: &mut TcpStream) -> (i32, Vec<u8>) {
	let length = read_varint(stream).await as usize;
	let mut body = vec![0; length];
	stream.read_exact(&mut body).await.unwrap();
	let (id, rest) = (body[0] as i32, body[1..].to_vec());
	(id, rest)
}

fn string_payload(payload: &[u8]) -> String {
	let mut length = 0usize;
	let mut index = 0;
	loop {
		let byte = payload[index];
		length |= usize::from(byte & 0x7F) << (7 * index);
		index += 1;
		if byte & 0x80 == 0 {
			break;
		}
	}
	String::from_utf8(payload[index..index + length].to_vec()).unwrap()
}

/// A Minecraft server stand-in: it writes its tag once, then echoes every byte, so the client
/// sees exactly what reached the backend.
async fn echo_backend(tag: u8) -> SocketAddr {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = listener.local_addr().unwrap();
	tokio::spawn(async move {
		while let Ok((mut stream, _)) = listener.accept().await {
			tokio::spawn(async move {
				stream.write_all(&[tag]).await.unwrap();
				let (mut read, mut write) = stream.split();
				let _ = tokio::io::copy(&mut read, &mut write).await;
			});
		}
	});
	addr
}

async fn closed_port() -> SocketAddr {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	listener.local_addr().unwrap()
}

fn table(entries: &[(&str, SocketAddr, bool)]) -> RouteTable {
	let mut builder = RouteTable::builder();
	for &(host, addr, proxy_protocol) in entries {
		builder.java(host, JavaBackend { addr, proxy_protocol });
	}
	builder.build()
}

async fn start(routes: Routes, config: MinecraftConfig) -> (SocketAddr, CancellationToken) {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let addr = listener.local_addr().unwrap();
	let shutdown = CancellationToken::new();
	let router = MinecraftRouter::new(routes, config);
	let token = shutdown.clone();
	tokio::spawn(async move { router.serve(listener, token).await });
	(addr, shutdown)
}

async fn read_exactly(stream: &mut TcpStream, len: usize) -> Vec<u8> {
	let mut bytes = vec![0; len];
	tokio::time::timeout(WAIT, stream.read_exact(&mut bytes)).await.expect("the reply came in time").unwrap();
	bytes
}

async fn assert_closed(stream: &mut TcpStream) {
	let mut byte = [0u8; 1];
	let read = tokio::time::timeout(WAIT, stream.read(&mut byte)).await.expect("the router closed the connection in time");
	assert!(matches!(read, Ok(0) | Err(_)), "expected a closed connection, got {read:?}");
}

#[tokio::test]
async fn routes_by_host_and_alias_and_replays_the_handshake() {
	let survival = echo_backend(b'S').await;
	let creative = echo_backend(b'C').await;
	let routes = Routes::new(table(&[
		("survival.drew.example.com", survival, false),
		("smp.drew.example.com", survival, false),
		("creative.drew.example.com", creative, false),
	]));
	let (router, _shutdown) = start(routes, MinecraftConfig::default()).await;
	for (address, tag) in [
		("survival.drew.example.com", b'S'),
		("SMP.Drew.Example.com.\0FML3\0", b'S'),
		("creative.drew.example.com", b'C'),
	] {
		let mut client = TcpStream::connect(router).await.unwrap();
		let mut sent = handshake(address, 2);
		sent.extend(login_start("Steve"));
		client.write_all(&sent[..3]).await.unwrap();
		tokio::time::sleep(Duration::from_millis(20)).await;
		client.write_all(&sent[3..]).await.unwrap();
		let received = read_exactly(&mut client, 1 + sent.len()).await;
		assert_eq!(received[0], tag, "{address:?}");
		assert_eq!(&received[1..], sent, "{address:?}");
	}
}

#[tokio::test]
async fn proxy_protocol_routes_get_a_v2_header_first() {
	let backend = echo_backend(b'P').await;
	let routes = Routes::new(table(&[("survival.drew.example.com", backend, true)]));
	let (router, _shutdown) = start(routes, MinecraftConfig::default()).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	let sent = handshake("survival.drew.example.com", 1);
	client.write_all(&sent).await.unwrap();
	let received = read_exactly(&mut client, 1 + 28 + sent.len()).await;
	assert_eq!(received[0], b'P');
	let header = Header::try_from(&received[1..29]).unwrap();
	let Addresses::IPv4(addresses) = header.addresses else { panic!("expected IPv4 addresses") };
	let local = client.local_addr().unwrap();
	assert_eq!(SocketAddr::from((addresses.source_address, addresses.source_port)), local);
	assert_eq!(SocketAddr::from((addresses.destination_address, addresses.destination_port)), router);
	assert_eq!(&received[29..], sent);
}

#[tokio::test]
async fn unknown_hosts_get_a_status_reply_and_a_pong() {
	let (router, _shutdown) = start(Routes::default(), MinecraftConfig::default()).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	let mut sent = handshake("nobody.drew.example.com", 1);
	sent.extend(packet(0x00, &[]));
	client.write_all(&sent).await.unwrap();
	let (id, payload) = tokio::time::timeout(WAIT, read_packet(&mut client)).await.unwrap();
	assert_eq!(id, 0x00);
	let status: serde_json::Value = serde_json::from_str(&string_payload(&payload)).unwrap();
	assert_eq!(status["description"]["text"], "No server at this address");
	assert_eq!(status["version"]["protocol"], PROTOCOL);
	client.write_all(&packet(0x01, &7_i64.to_be_bytes())).await.unwrap();
	let (id, payload) = tokio::time::timeout(WAIT, read_packet(&mut client)).await.unwrap();
	assert_eq!((id, payload), (0x01, 7_i64.to_be_bytes().to_vec()));
}

#[tokio::test]
async fn unknown_hosts_refuse_logins() {
	let (router, _shutdown) = start(Routes::default(), MinecraftConfig::default()).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	let mut sent = handshake("nobody.drew.example.com", 2);
	sent.extend(login_start("Steve"));
	client.write_all(&sent).await.unwrap();
	let (id, payload) = tokio::time::timeout(WAIT, read_packet(&mut client)).await.unwrap();
	assert_eq!(id, 0x00);
	let reason: serde_json::Value = serde_json::from_str(&string_payload(&payload)).unwrap();
	assert_eq!(reason["text"], "No server at this address");
}

#[tokio::test]
async fn a_backend_that_refuses_is_reported_offline() {
	let routes = Routes::new(table(&[("survival.drew.example.com", closed_port().await, false)]));
	let (router, _shutdown) = start(routes, MinecraftConfig::default()).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	let mut sent = handshake("survival.drew.example.com", 1);
	sent.extend(packet(0x00, &[]));
	client.write_all(&sent).await.unwrap();
	let (_, payload) = tokio::time::timeout(WAIT, read_packet(&mut client)).await.unwrap();
	let status: serde_json::Value = serde_json::from_str(&string_payload(&payload)).unwrap();
	assert_eq!(status["description"]["text"], "Server offline");
}

#[tokio::test]
async fn legacy_pings_are_closed() {
	let backend = echo_backend(b'L').await;
	let routes = Routes::new(table(&[("survival.drew.example.com", backend, false)]));
	let (router, _shutdown) = start(routes, MinecraftConfig::default()).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	client.write_all(&[0xFE, 0x01, 0xFA]).await.unwrap();
	assert_closed(&mut client).await;
}

#[tokio::test]
async fn silent_clients_time_out() {
	let config = MinecraftConfig { handshake_timeout: Duration::from_millis(200), ..MinecraftConfig::default() };
	let (router, _shutdown) = start(Routes::default(), config).await;
	let mut client = TcpStream::connect(router).await.unwrap();
	client.write_all(&[0x10, 0x00]).await.unwrap();
	assert_closed(&mut client).await;
}

#[tokio::test]
async fn swapping_routes_leaves_open_connections_alone() {
	let old = echo_backend(b'O').await;
	let new = echo_backend(b'N').await;
	let routes = Routes::new(table(&[("survival.drew.example.com", old, false)]));
	let (router, _shutdown) = start(routes.clone(), MinecraftConfig::default()).await;

	let mut open = TcpStream::connect(router).await.unwrap();
	let sent = handshake("survival.drew.example.com", 2);
	open.write_all(&sent).await.unwrap();
	assert_eq!(read_exactly(&mut open, 1 + sent.len()).await[0], b'O');

	routes.store(table(&[("survival.drew.example.com", new, false)]));
	open.write_all(b"still here").await.unwrap();
	assert_eq!(read_exactly(&mut open, 10).await, b"still here");

	let mut fresh = TcpStream::connect(router).await.unwrap();
	fresh.write_all(&sent).await.unwrap();
	assert_eq!(read_exactly(&mut fresh, 1 + sent.len()).await[0], b'N');

	routes.store(RouteTable::default());
	open.write_all(b"after removal").await.unwrap();
	assert_eq!(read_exactly(&mut open, 13).await, b"after removal");
	let mut gone = TcpStream::connect(router).await.unwrap();
	let mut status = handshake("survival.drew.example.com", 1);
	status.extend(packet(0x00, &[]));
	gone.write_all(&status).await.unwrap();
	let (_, payload) = tokio::time::timeout(WAIT, read_packet(&mut gone)).await.unwrap();
	assert!(string_payload(&payload).contains("No server at this address"));
}

#[tokio::test]
async fn one_client_cannot_hold_more_than_its_share() {
	let backend = echo_backend(b'E').await;
	let routes = Routes::new(table(&[("survival.drew.example.com", backend, false)]));
	let config = MinecraftConfig { limits: Limits { per_ip: 2, total: 100 }, ..MinecraftConfig::default() };
	let (router, _shutdown) = start(routes, config).await;
	let sent = handshake("survival.drew.example.com", 2);
	let mut held = Vec::new();
	for _ in 0..2 {
		let mut client = TcpStream::connect(router).await.unwrap();
		client.write_all(&sent).await.unwrap();
		read_exactly(&mut client, 1 + sent.len()).await;
		held.push(client);
	}
	let mut refused = TcpStream::connect(router).await.unwrap();
	assert_closed(&mut refused).await;

	drop(held.pop());
	tokio::time::sleep(Duration::from_millis(100)).await;
	let mut again = TcpStream::connect(router).await.unwrap();
	again.write_all(&sent).await.unwrap();
	assert_eq!(read_exactly(&mut again, 1 + sent.len()).await[0], b'E');
}

#[tokio::test]
async fn shutdown_stops_accepting() {
	let (router, shutdown) = start(Routes::default(), MinecraftConfig::default()).await;
	shutdown.cancel();
	tokio::time::sleep(Duration::from_millis(100)).await;
	let refused = tokio::time::timeout(WAIT, TcpStream::connect(router)).await.unwrap();
	assert!(refused.is_err(), "the listener should be closed");
}
