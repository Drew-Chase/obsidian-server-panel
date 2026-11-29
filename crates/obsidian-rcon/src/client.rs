use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::{Result, RconError};

pub(crate) const AUTH: i32 = 3;
pub(crate) const EXEC: i32 = 2;
pub(crate) const AUTH_RESPONSE: i32 = 2;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PACKET: usize = 1 << 20;
/// A body this long may continue in a further packet with the same id.
const CONTINUED_BODY: usize = 4000;
const CONTINUATION_TIMEOUT: Duration = Duration::from_millis(100);

pub struct RconClient {
	stream: TcpStream,
	next_id: i32,
}

impl RconClient {
	pub async fn connect(address: SocketAddr, password: &str) -> Result<Self> {
		let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await.map_err(|_| RconError::NoResponse)??;
		let mut client = Self { stream, next_id: 1 };
		let id = client.allocate_id();
		client.send(id, AUTH, password).await?;
		loop {
			let (reply, kind, _) = client.receive().await?;
			if kind == AUTH_RESPONSE {
				return if reply == id { Ok(client) } else { Err(RconError::AuthFailed) };
			}
		}
	}

	pub async fn command(&mut self, command: &str) -> Result<String> {
		let id = self.allocate_id();
		self.send(id, EXEC, command).await?;
		let mut body = String::new();
		loop {
			let (reply, _, chunk) = self.receive().await?;
			if reply != id {
				continue;
			}
			let continues = chunk.len() >= CONTINUED_BODY;
			body.push_str(&chunk);
			if !continues {
				return Ok(body);
			}
			match timeout(CONTINUATION_TIMEOUT, self.receive()).await {
				Ok(Ok((next, _, more))) if next == id => body.push_str(&more),
				_ => return Ok(body),
			}
		}
	}

	fn allocate_id(&mut self) -> i32 {
		let id = self.next_id;
		self.next_id = self.next_id.wrapping_add(1).max(1);
		id
	}

	async fn send(&mut self, id: i32, kind: i32, body: &str) -> Result<()> {
		let mut packet = Vec::with_capacity(body.len() + 14);
		packet.extend_from_slice(&((body.len() + 10) as i32).to_le_bytes());
		packet.extend_from_slice(&id.to_le_bytes());
		packet.extend_from_slice(&kind.to_le_bytes());
		packet.extend_from_slice(body.as_bytes());
		packet.extend_from_slice(&[0, 0]);
		timeout(READ_TIMEOUT, self.stream.write_all(&packet)).await.map_err(|_| RconError::NoResponse)??;
		Ok(())
	}

	async fn receive(&mut self) -> Result<(i32, i32, String)> {
		let mut length = [0_u8; 4];
		self.read(&mut length).await?;
		let length = i32::from_le_bytes(length);
		if !(10..=MAX_PACKET as i32).contains(&length) {
			return Err(RconError::Protocol("the server sent a malformed packet"));
		}
		let mut payload = vec![0_u8; length as usize];
		self.read(&mut payload).await?;
		let id = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
		let kind = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
		let body = String::from_utf8_lossy(&payload[8..payload.len() - 2]).into_owned();
		Ok((id, kind, body))
	}

	async fn read(&mut self, buffer: &mut [u8]) -> Result<()> {
		timeout(READ_TIMEOUT, self.stream.read_exact(buffer)).await.map_err(|_| RconError::NoResponse)??;
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use std::net::SocketAddr;

	use super::*;
	use crate::testing::{PASSWORD, authenticate, bind, echo_server, packet, reply};

	fn address(port: u16) -> SocketAddr {
		SocketAddr::from(([127, 0, 0, 1], port))
	}

	#[tokio::test]
	async fn runs_commands_after_authenticating() {
		let mut client = RconClient::connect(address(echo_server().await), PASSWORD).await.unwrap();
		assert_eq!(client.command("list").await.unwrap(), "ran: list");
		assert_eq!(client.command("data get entity @a Pos").await.unwrap(), "ran: data get entity @a Pos");
	}

	#[tokio::test]
	async fn refuses_a_wrong_password() {
		let error = RconClient::connect(address(echo_server().await), "guess").await.err().expect("authentication fails");
		assert!(matches!(error, RconError::AuthFailed));
	}

	#[tokio::test]
	async fn skips_replies_to_other_requests() {
		let (listener, port) = bind().await;
		tokio::spawn(async move {
			let (mut stream, _) = listener.accept().await.unwrap();
			authenticate(&mut stream).await;
			let (id, _, _) = packet(&mut stream).await;
			reply(&mut stream, id + 100, 0, "stray").await;
			reply(&mut stream, id, 0, "ok").await;
		});
		let mut client = RconClient::connect(address(port), PASSWORD).await.unwrap();
		assert_eq!(client.command("list").await.unwrap(), "ok");
	}
}
