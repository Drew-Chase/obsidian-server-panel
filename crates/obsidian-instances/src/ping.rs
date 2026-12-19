//! Server List Ping against the local game port. A modern reply needs the version and player fields, which vanilla fills
//! in only once the world has loaded, so it doubles as a readiness signal.

use std::time::Duration;

use serde_json::Value;
use ppp::v2::{Builder, Command, Protocol, Version};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::roster::ANONYMOUS_UUID;

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const LOCALHOST: &str = "127.0.0.1";
const LEGACY_REPLY: u8 = 0xFF;

pub(crate) struct Probe {
	pub online: u32,
	pub max: u32,
	pub motd: String,
	pub names: Vec<String>,
	/// Pre-1.7 servers answer the legacy ping while the world is still loading, so only a modern reply proves readiness.
	pub modern: bool,
	/// The JSON of a modern reply, kept for the server list while the server sleeps.
	pub raw: Vec<u8>,
}

pub(crate) async fn probe_server(port: u16, proxy_protocol: bool) -> Option<Probe> {
	let attempt = async {
		let mut stream = TcpStream::connect((LOCALHOST, port)).await.ok()?;
		if proxy_protocol {
			stream.write_all(&proxy_header(&stream)?).await.ok()?;
		}
		let response =
			craftping::tokio::ping(&mut stream, LOCALHOST, port, craftping::PROTOCOL_VERSION_NOT_SET).await.ok()?;
		Some(Probe {
			online: response.online_players as u32,
			max: response.max_players as u32,
			motd: response.description.as_ref().map(plain_text).unwrap_or_default(),
			modern: response.raw().first() != Some(&LEGACY_REPLY),
			raw: response.raw().to_vec(),
			names: response
				.sample
				.unwrap_or_default()
				.into_iter()
				.filter(|player| player.id != ANONYMOUS_UUID)
				.map(|player| player.name)
				.collect(),
		})
	};
	tokio::time::timeout(PROBE_TIMEOUT, attempt).await.ok().flatten()
}

/// A server that expects PROXY protocol drops connections without the header, the panel's own included.
fn proxy_header(stream: &TcpStream) -> Option<Vec<u8>> {
	let addresses = (stream.local_addr().ok()?, stream.peer_addr().ok()?);
	Builder::with_addresses(Version::Two | Command::Proxy, Protocol::Stream, addresses).build().ok()
}

fn plain_text(value: &Value) -> String {
	match value {
		Value::String(text) => text.clone(),
		Value::Array(parts) => parts.iter().map(plain_text).collect(),
		Value::Object(object) => {
			let mut text = object.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();
			if let Some(Value::Array(extra)) = object.get("extra") {
				text.extend(extra.iter().map(plain_text));
			}
			text
		}
		_ => String::new(),
	}
}

#[cfg(test)]
mod tests {
	use tokio::io::{AsyncReadExt, AsyncWriteExt};
	use tokio::net::TcpListener;

	use super::*;

	fn varint(mut value: u32, out: &mut Vec<u8>) {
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

	fn status_packet(json: &str) -> Vec<u8> {
		let mut body = vec![0x00];
		varint(json.len() as u32, &mut body);
		body.extend_from_slice(json.as_bytes());
		let mut packet = Vec::new();
		varint(body.len() as u32, &mut packet);
		packet.extend(body);
		packet
	}

	fn legacy_packet(fields: &[&str]) -> Vec<u8> {
		let text = fields.join("\0");
		let units: Vec<u16> = text.encode_utf16().collect();
		let mut packet = vec![LEGACY_REPLY];
		packet.extend_from_slice(&(units.len() as u16).to_be_bytes());
		packet.extend(units.iter().flat_map(|unit| unit.to_be_bytes()));
		packet
	}

	async fn serve(replies: Vec<Vec<u8>>) -> u16 {
		let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
		let port = listener.local_addr().unwrap().port();
		tokio::spawn(async move {
			let (mut socket, _) = listener.accept().await.unwrap();
			for reply in replies {
				let mut request = [0u8; 64];
				let _ = socket.read(&mut request).await;
				let _ = socket.write_all(&reply).await;
			}
		});
		port
	}

	#[tokio::test]
	async fn a_loaded_server_is_ready() {
		let json = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":20,"online":1,"sample":[{"name":"Steve","id":"8667ba71-b85a-4004-af54-457a9734eed7"}]},"description":{"text":"A ","extra":["Server"]}}"#;
		let probe = probe_server(serve(vec![status_packet(json)]).await, false).await.expect("probe");
		assert!(probe.modern);
		assert_eq!((probe.online, probe.max), (1, 20));
		assert_eq!(probe.motd, "A Server");
		assert_eq!(probe.names, ["Steve"]);
	}

	#[tokio::test]
	async fn a_server_still_loading_its_world_is_not_ready() {
		let json = r#"{"description":{"text":"A Minecraft Server"}}"#;
		assert!(probe_server(serve(vec![status_packet(json)]).await, false).await.is_none());
	}

	#[tokio::test]
	async fn a_closed_port_is_not_ready() {
		let port = {
			let listener = TcpListener::bind((LOCALHOST, 0)).await.unwrap();
			listener.local_addr().unwrap().port()
		};
		assert!(probe_server(port, false).await.is_none());
	}

	#[tokio::test]
	async fn a_legacy_reply_is_not_modern() {
		let reply = legacy_packet(&["\u{a7}1", "78", "1.6.4", "A Minecraft Server", "0", "20"]);
		let probe = probe_server(serve(vec![vec![0x02, 0x05, 0x00], reply]).await, false).await.expect("probe");
		assert!(!probe.modern);
		assert_eq!(probe.max, 20);
	}
}
