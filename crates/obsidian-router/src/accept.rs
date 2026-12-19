use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use crate::limit::{ConnectionLimiter, ConnectionSlot};
use crate::splice::tune;

/// Pauses accepting after an error such as running out of file descriptors, instead of spinning.
const ACCEPT_RETRY: Duration = Duration::from_millis(100);

/// Accepts until `shutdown` fires and hands each connection that fits the limits to `spawn`.
/// Connections over the limits are closed at once.
pub(crate) async fn accept_loop<F>(listener: &TcpListener, shutdown: &CancellationToken, limiter: &ConnectionLimiter, what: &str, mut spawn: F)
where
	F: FnMut(TcpStream, SocketAddr, ConnectionSlot),
{
	loop {
		let (stream, peer) = tokio::select! {
			() = shutdown.cancelled() => return,
			accepted = listener.accept() => match accepted {
				Ok(accepted) => accepted,
				Err(error) => {
					tracing::debug!(%error, "the {what} listener could not accept a connection");
					tokio::time::sleep(ACCEPT_RETRY).await;
					continue;
				}
			},
		};
		let Some(slot) = limiter.try_acquire(peer.ip()) else {
			tracing::trace!(%peer, "a {what} connection was over the connection limits");
			continue;
		};
		tune(&stream);
		spawn(stream, peer, slot);
	}
}
