use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::client::{AUTH, AUTH_RESPONSE, EXEC};

pub const PASSWORD: &str = "secret";

pub async fn bind() -> (TcpListener, u16) {
	let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
	let port = listener.local_addr().unwrap().port();
	(listener, port)
}

pub async fn packet(stream: &mut TcpStream) -> (i32, i32, String) {
	let mut length = [0_u8; 4];
	stream.read_exact(&mut length).await.unwrap();
	let mut payload = vec![0_u8; i32::from_le_bytes(length) as usize];
	stream.read_exact(&mut payload).await.unwrap();
	let id = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
	let kind = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
	(id, kind, String::from_utf8_lossy(&payload[8..payload.len() - 2]).into_owned())
}

pub async fn reply(stream: &mut TcpStream, id: i32, kind: i32, body: &str) {
	let mut bytes = ((body.len() + 10) as i32).to_le_bytes().to_vec();
	bytes.extend_from_slice(&id.to_le_bytes());
	bytes.extend_from_slice(&kind.to_le_bytes());
	bytes.extend_from_slice(body.as_bytes());
	bytes.extend_from_slice(&[0, 0]);
	stream.write_all(&bytes).await.unwrap();
}

/// Answers the handshake, and reports whether the password was accepted.
pub async fn authenticate(stream: &mut TcpStream) -> bool {
	let (id, kind, password) = packet(stream).await;
	assert_eq!(kind, AUTH);
	let accepted = password == PASSWORD;
	reply(stream, id, 0, "").await;
	reply(stream, if accepted { id } else { -1 }, AUTH_RESPONSE, "").await;
	accepted
}

/// Accepts one connection and echoes every command back as `ran: <command>`.
pub async fn echo_server() -> u16 {
	let (listener, port) = bind().await;
	tokio::spawn(async move {
		let (mut stream, _) = listener.accept().await.unwrap();
		if !authenticate(&mut stream).await {
			return;
		}
		loop {
			let (id, kind, command) = packet(&mut stream).await;
			if kind == EXEC {
				reply(&mut stream, id, 0, &format!("ran: {command}")).await;
			}
		}
	});
	port
}

/// Answers one command per connection, then closes the connection.
pub async fn one_shot_server() -> u16 {
	let (listener, port) = bind().await;
	tokio::spawn(async move {
		loop {
			let (mut stream, _) = listener.accept().await.unwrap();
			authenticate(&mut stream).await;
			let (id, _, command) = packet(&mut stream).await;
			reply(&mut stream, id, 0, &format!("ran: {command}")).await;
		}
	});
	port
}

/// Authenticates, then reads commands without ever answering them.
pub async fn silent_server() -> u16 {
	let (listener, port) = bind().await;
	tokio::spawn(async move {
		loop {
			let (mut stream, _) = listener.accept().await.unwrap();
			authenticate(&mut stream).await;
			tokio::spawn(async move {
				let mut sink = [0_u8; 256];
				while stream.read(&mut sink).await.unwrap_or(0) > 0 {}
			});
		}
	});
	port
}
