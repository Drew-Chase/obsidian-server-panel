use std::net::SocketAddr;
use std::time::Duration;

use tokio::time::timeout;

use crate::{Result, RconClient, RconError};

pub struct RconLink {
	address: SocketAddr,
	password: String,
	client: Option<RconClient>,
}

impl RconLink {
	pub fn new(address: SocketAddr, password: impl Into<String>) -> Self {
		Self { address, password: password.into(), client: None }
	}

	/// Runs one command within `limit`, connecting first when needed. Any failure drops the connection, so the next call
	/// starts from a fresh one.
	pub async fn command(&mut self, command: &str, limit: Duration) -> Result<String> {
		let previous = self.client.take();
		let (client, reply) = timeout(limit, async {
			let mut client = match previous {
				Some(client) => client,
				None => RconClient::connect(self.address, &self.password).await?,
			};
			let reply = client.command(command).await?;
			Ok::<_, RconError>((client, reply))
		})
		.await
		.map_err(|_| RconError::NoResponse)??;
		self.client = Some(client);
		Ok(reply)
	}
}

#[cfg(test)]
mod tests {
	use std::time::Duration;

	use super::*;
	use crate::testing::{PASSWORD, one_shot_server, silent_server};

	const LIMIT: Duration = Duration::from_secs(2);

	fn link(port: u16) -> RconLink {
		RconLink::new(SocketAddr::from(([127, 0, 0, 1], port)), PASSWORD)
	}

	#[tokio::test]
	async fn reconnects_after_the_connection_drops() {
		let mut link = link(one_shot_server().await);
		assert_eq!(link.command("list", LIMIT).await.unwrap(), "ran: list");
		assert!(link.command("list", LIMIT).await.is_err());
		assert_eq!(link.command("list", LIMIT).await.unwrap(), "ran: list");
	}

	#[tokio::test]
	async fn a_silent_server_times_out() {
		let mut link = link(silent_server().await);
		let error = link.command("list", Duration::from_millis(200)).await.expect_err("no answer");
		assert!(matches!(error, RconError::NoResponse));
	}
}
