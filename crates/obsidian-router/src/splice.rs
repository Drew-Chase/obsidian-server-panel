use std::time::Duration;

use socket2::{SockRef, TcpKeepalive};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

/// How long the other direction may keep going after one side hangs up. Without it a client
/// that vanished without a FIN would hold its connection slot forever.
const HALF_CLOSE_GRACE: Duration = Duration::from_secs(15);
const KEEPALIVE_IDLE: Duration = Duration::from_secs(60);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);

/// Copies both ways until both sides finish, or one finishes and the other stays open past the grace period.
pub(crate) async fn splice<CR, CW, BR, BW>(mut client_read: CR, mut client_write: CW, mut backend_read: BR, mut backend_write: BW)
where
	CR: AsyncRead + Unpin,
	CW: AsyncWrite + Unpin,
	BR: AsyncRead + Unpin,
	BW: AsyncWrite + Unpin,
{
	let upstream = async {
		let _ = tokio::io::copy(&mut client_read, &mut backend_write).await;
		let _ = backend_write.shutdown().await;
	};
	let downstream = async {
		let _ = tokio::io::copy(&mut backend_read, &mut client_write).await;
		let _ = client_write.shutdown().await;
	};
	tokio::pin!(upstream, downstream);
	tokio::select! {
		() = &mut upstream => { let _ = tokio::time::timeout(HALF_CLOSE_GRACE, downstream).await; }
		() = &mut downstream => { let _ = tokio::time::timeout(HALF_CLOSE_GRACE, upstream).await; }
	}
}

pub(crate) fn tune(stream: &TcpStream) {
	let _ = stream.set_nodelay(true);
	let keepalive = TcpKeepalive::new().with_time(KEEPALIVE_IDLE).with_interval(KEEPALIVE_INTERVAL);
	let _ = SockRef::from(stream).set_tcp_keepalive(&keepalive);
}
