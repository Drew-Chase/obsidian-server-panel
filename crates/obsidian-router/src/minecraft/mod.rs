mod protocol;
mod proxy_header;

use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use self::protocol::{Handshake, Intent, LEGACY_PING, PING};
use crate::accept::accept_loop;
use crate::limit::{ConnectionLimiter, Limits};
use crate::splice::{splice, tune};
use crate::table::{JavaBackend, Routes};

const UNKNOWN_HOST: &str = "No server at this address";
const OFFLINE: &str = "Server offline";
const READ_CHUNK: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MinecraftConfig {
	/// How long a client may take to send its handshake.
	pub handshake_timeout: Duration,
	pub connect_timeout: Duration,
	/// How long the router's own status or disconnect exchange may last.
	pub reply_timeout: Duration,
	pub limits: Limits,
}

impl Default for MinecraftConfig {
	fn default() -> Self {
		Self {
			handshake_timeout: Duration::from_secs(5),
			connect_timeout: Duration::from_secs(5),
			reply_timeout: Duration::from_secs(10),
			limits: Limits { per_ip: 16, total: 8192 },
		}
	}
}

/// Routes Java connections by the host name in their handshake. Clones share the routes and the
/// connection limits, so serving IPv4 and IPv6 listeners from clones of one router counts a
/// client once.
#[derive(Debug, Clone)]
pub struct MinecraftRouter(Arc<Inner>);

#[derive(Debug)]
struct Inner {
	routes: Routes,
	config: MinecraftConfig,
	limiter: ConnectionLimiter,
}

impl MinecraftRouter {
	pub fn new(routes: Routes, config: MinecraftConfig) -> Self {
		Self(Arc::new(Inner { routes, limiter: ConnectionLimiter::new(config.limits), config }))
	}

	/// Accepts until `shutdown` fires. Connections already routed keep running on their own tasks.
	pub async fn serve(&self, listener: TcpListener, shutdown: CancellationToken) {
		accept_loop(&listener, &shutdown, &self.0.limiter, "Minecraft", |stream, peer, slot| {
			let inner = Arc::clone(&self.0);
			tokio::spawn(async move {
				let _slot = slot;
				if let Err(error) = inner.handle(stream, peer).await {
					tracing::debug!(%error, %peer, "a Minecraft connection ended early");
				}
			});
		})
		.await;
	}
}

impl Inner {
	async fn handle(&self, mut client: TcpStream, peer: SocketAddr) -> io::Result<()> {
		let read = tokio::time::timeout(self.config.handshake_timeout, read_handshake(&mut client)).await;
		let Some((handshake, buffer)) = read.map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no handshake in time"))?? else {
			return Ok(());
		};
		let Some(backend) = self.routes.load().java(&handshake.host) else {
			tracing::debug!(host = handshake.host, %peer, "a Minecraft client asked for an unknown host");
			return self.reply(client, &handshake, &buffer, UNKNOWN_HOST).await;
		};
		match tokio::time::timeout(self.config.connect_timeout, TcpStream::connect(backend.addr)).await {
			Ok(Ok(server)) => forward(client, server, backend, peer, &buffer).await,
			Ok(Err(error)) => {
				tracing::debug!(%error, backend = %backend.addr, host = handshake.host, "a Minecraft backend refused the connection");
				self.reply(client, &handshake, &buffer, OFFLINE).await
			}
			Err(_) => {
				tracing::debug!(backend = %backend.addr, host = handshake.host, "a Minecraft backend did not answer in time");
				self.reply(client, &handshake, &buffer, OFFLINE).await
			}
		}
	}

	/// Answers a status ping or refuses a login with `text`, then waits for the client to hang up
	/// so the reply is not lost to a reset.
	async fn reply(&self, mut client: TcpStream, handshake: &Handshake, buffer: &[u8], text: &str) -> io::Result<()> {
		let (read, mut write) = client.split();
		let mut reader = (&buffer[handshake.len..]).chain(read);
		let exchange = async {
			match handshake.intent {
				Intent::Status => {
					if protocol::is_status_request(&protocol::read_packet(&mut reader).await?) {
						write.write_all(&protocol::status_response(&status_json(handshake.protocol, text))).await?;
						let ping = protocol::read_packet(&mut reader).await?;
						if ping.id == PING {
							write.write_all(&protocol::pong(&ping.payload)).await?;
						}
					}
				}
				Intent::Login => write.write_all(&protocol::login_disconnect(&json!({ "text": text }).to_string())).await?,
			}
			write.flush().await?;
			let mut rest = [0u8; 256];
			while reader.read(&mut rest).await? > 0 {}
			io::Result::Ok(())
		};
		match tokio::time::timeout(self.config.reply_timeout, exchange).await {
			Ok(result) => result,
			Err(_) => Ok(()),
		}
	}
}

/// Reads up to the end of the handshake, keeping every byte for the backend. `None` is a pre-1.7
/// server list ping, which the router closes.
async fn read_handshake(client: &mut TcpStream) -> io::Result<Option<(Handshake, Vec<u8>)>> {
	let mut buffer = Vec::with_capacity(READ_CHUNK);
	loop {
		buffer.reserve(READ_CHUNK);
		if client.read_buf(&mut buffer).await? == 0 {
			return Err(io::ErrorKind::UnexpectedEof.into());
		}
		if buffer[0] == LEGACY_PING {
			return Ok(None);
		}
		if let Some(handshake) = protocol::parse_handshake(&buffer)? {
			return Ok(Some((handshake, buffer)));
		}
	}
}

async fn forward(mut client: TcpStream, mut server: TcpStream, backend: JavaBackend, peer: SocketAddr, buffer: &[u8]) -> io::Result<()> {
	tune(&server);
	let mut head = if backend.proxy_protocol { proxy_header::proxy_v2(peer, client.local_addr()?)? } else { Vec::new() };
	head.extend_from_slice(buffer);
	server.write_all(&head).await?;
	let (client_read, client_write) = client.split();
	let (server_read, server_write) = server.split();
	splice(client_read, client_write, server_read, server_write).await;
	Ok(())
}

fn status_json(protocol: i32, text: &str) -> String {
	json!({
		"version": { "name": "Obsidian", "protocol": protocol },
		"players": { "max": 0, "online": 0 },
		"description": { "text": text },
	})
	.to_string()
}
