use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use socket2::{Domain, Socket, Type};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use crate::manager::InstanceManager;
use crate::model::Instance;
use crate::properties;
use crate::sleep::protocol::{self, Intent, LEGACY_PING, PING};
use crate::sleep::proxy_header;
use crate::sleep::status::Presence;

const MAX_CONNECTIONS: usize = 32;
const BACKLOG: i32 = 128;
const EXCHANGE_LIMIT: Duration = Duration::from_secs(20);
const PING_WAIT: Duration = Duration::from_secs(5);
const LINGER: Duration = Duration::from_secs(2);
const BIND_ATTEMPTS: u32 = 10;
const BIND_RETRY: Duration = Duration::from_secs(3);
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

struct Context {
	manager: InstanceManager,
	instance: Instance,
	properties: BTreeMap<String, String>,
	presence: Presence,
}

/// Listens on the server's port until the task is aborted. Connections already accepted finish on their own tasks, so a
/// player who woke the server still gets the answer.
pub(crate) async fn run(manager: InstanceManager, instance: Instance) {
	let id = instance.id;
	let properties = properties::read(&instance.directory).await.unwrap_or_default();
	let listeners = match bind_retrying(server_ip(&properties), instance.port).await {
		Ok(listeners) => listeners,
		Err(error) => {
			tracing::warn!(%error, instance = id, port = instance.port, "the sleeping server could not listen on its port");
			manager.panel_line(id, &format!("Wake on join could not listen on port {}: {error}", instance.port));
			manager.unmap_idle_game_upnp(id).await;
			return;
		}
	};
	let presence = Presence::load(&instance, &properties).await;
	manager.mark_sleeping(id, true);
	let upnp_instance = instance.clone();
	let context = Arc::new(Context { manager: manager.clone(), instance, properties, presence });
	let permits = Arc::new(Semaphore::new(MAX_CONNECTIONS));
	let forward = manager.map_sleeping_upnp(&upnp_instance);
	tokio::pin!(forward);
	let mut forwarded = false;
	loop {
		let accepted = tokio::select! {
			() = &mut forward, if !forwarded => {
				forwarded = true;
				continue;
			}
			accepted = accept(&listeners) => accepted,
		};
		let (stream, peer) = match accepted {
			Ok(accepted) => accepted,
			Err(error) => {
				tracing::debug!(%error, instance = id, "the sleeping server could not accept a connection");
				tokio::time::sleep(ACCEPT_RETRY).await;
				continue;
			}
		};
		let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else { continue };
		let context = Arc::clone(&context);
		tokio::spawn(async move {
			let _permit = permit;
			if let Ok(Err(error)) = tokio::time::timeout(EXCHANGE_LIMIT, answer(stream, peer, &context)).await {
				tracing::debug!(%error, instance = context.instance.id, %peer, "a connection to a sleeping server ended early");
			}
		});
	}
}

async fn accept(listeners: &[TcpListener]) -> io::Result<(TcpStream, SocketAddr)> {
	let pending = listeners.iter().map(|listener| Box::pin(listener.accept()));
	futures_util::future::select_all(pending).await.0
}

fn server_ip(properties: &BTreeMap<String, String>) -> Option<IpAddr> {
	properties.get("server-ip").and_then(|value| value.trim().parse().ok())
}

async fn bind_retrying(address: Option<IpAddr>, port: u16) -> io::Result<Vec<TcpListener>> {
	let mut attempt = 1;
	loop {
		match bind(address, port) {
			Ok(listeners) => return Ok(listeners),
			Err(error) if attempt == BIND_ATTEMPTS => return Err(error),
			Err(_) => {
				attempt += 1;
				tokio::time::sleep(BIND_RETRY).await;
			}
		}
	}
}

/// Binds where the server itself would: its `server-ip`, or every IPv4 interface plus IPv6 when the host has it.
pub(crate) fn bind(address: Option<IpAddr>, port: u16) -> io::Result<Vec<TcpListener>> {
	match address.filter(|address| !address.is_unspecified()) {
		Some(address) => Ok(vec![listen(SocketAddr::new(address, port))?]),
		None => {
			let mut listeners = vec![listen(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)))?];
			if let Ok(listener) = listen(SocketAddr::from((Ipv6Addr::UNSPECIFIED, port))) {
				listeners.push(listener);
			}
			Ok(listeners)
		}
	}
}

fn listen(address: SocketAddr) -> io::Result<TcpListener> {
	let socket = Socket::new(Domain::for_address(address), Type::STREAM, Some(socket2::Protocol::TCP))?;
	if address.is_ipv6() {
		socket.set_only_v6(true)?;
	}
	// Lets the listener come back while connections it refused linger in TIME_WAIT. Windows would let it share a port.
	#[cfg(not(windows))]
	socket.set_reuse_address(true)?;
	socket.bind(&address.into())?;
	socket.listen(BACKLOG)?;
	socket.set_nonblocking(true)?;
	TcpListener::from_std(socket.into())
}

async fn answer(mut stream: TcpStream, peer: SocketAddr, context: &Context) -> io::Result<()> {
	let _ = stream.set_nodelay(true);
	let (mut read, mut write) = stream.split();
	let (replay, peer) = match context.manager.is_hosted() {
		true => proxy_header::read(&mut read, peer).await?,
		false => (Vec::new(), peer),
	};
	let mut reader = BufReader::new(std::io::Cursor::new(replay).chain(read));
	let first = reader.read_u8().await?;
	if first == LEGACY_PING {
		write.write_all(&context.presence.legacy_reply()).await?;
	} else {
		let handshake = protocol::handshake(&protocol::read_packet(Some(first), &mut reader).await?)?;
		match handshake.intent {
			Intent::Status => {
				if protocol::is_status_request(&protocol::read_packet(None, &mut reader).await?) {
					write.write_all(&protocol::status_response(&context.presence.status_json(handshake.protocol))).await?;
					if let Ok(Ok(ping)) = tokio::time::timeout(PING_WAIT, protocol::read_packet(None, &mut reader)).await
						&& ping.id == PING
					{
						write.write_all(&protocol::pong(&ping.payload)).await?;
					}
				}
			}
			Intent::Login => {
				let name = protocol::login_name(&protocol::read_packet(None, &mut reader).await?)?;
				let eta_secs = context.presence.startup_secs;
				let properties = properties::read(&context.instance.directory).await.unwrap_or_else(|_| context.properties.clone());
				let wake = context.manager.wake(&context.instance, &properties, &name, peer.ip(), eta_secs).await;
				write.write_all(&protocol::login_disconnect(&wake.reason_json())).await?;
			}
		}
	}
	write.flush().await?;
	// Waiting for the client to hang up first leaves the TIME_WAIT on its side, not on the server's port.
	let mut rest = [0u8; 256];
	let _ = tokio::time::timeout(LINGER, async {
		while reader.read(&mut rest).await.is_ok_and(|read| read > 0) {}
	})
	.await;
	Ok(())
}

