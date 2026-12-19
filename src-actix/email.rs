use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use obsidian_common::CommonError;

use crate::config::{SmtpConfig, SmtpTls};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub const SMTP_SETTING: &str = "smtp";
const APP_NAME: &str = "Obsidian";
const CODE_LIFETIME_MINUTES: u32 = 10;
const VERIFICATION_LIFETIME_MINUTES: u32 = 30;
const SMTP_TIMEOUT: Duration = Duration::from_secs(15);

/// SMTP from the environment or config file wins; otherwise the panel-managed setting applies.
pub async fn effective_smtp(state: &AppState) -> ApiResult<Option<SmtpConfig>> {
	if let Some(smtp) = &state.config.smtp {
		return Ok(Some(smtp.clone()));
	}
	Ok(state.auth.secret_setting(SMTP_SETTING).await?)
}

pub async fn send_login_code(state: &AppState, to: &str, code: &str) -> MailResult<()> {
	let body = format!(
		"Your {APP_NAME} verification code is {code}.\n\nIt expires in {CODE_LIFETIME_MINUTES} minutes. \
		 If you did not try to sign in, change your password."
	);
	send(state, to, &format!("{APP_NAME} sign-in code"), &body).await
}

pub async fn send_email_verification(state: &AppState, to: &str, code: &str) -> MailResult<()> {
	let body = format!(
		"Your {APP_NAME} confirmation code is {code}.\n\nEnter it under Settings, Account to confirm this address. \
		 It expires in {VERIFICATION_LIFETIME_MINUTES} minutes. If you did not add this address to an {APP_NAME} account, ignore this email."
	);
	send(state, to, &format!("Confirm your {APP_NAME} email address"), &body).await
}

pub async fn send_password_reset(state: &AppState, to: &str, link: &str) -> MailResult<()> {
	let body = format!(
		"Use this link to choose a new {APP_NAME} password. It expires in one hour and works once:\n\n{link}\n\n\
		 If you did not ask for a reset, ignore this email."
	);
	send(state, to, &format!("Reset your {APP_NAME} password"), &body).await
}

pub async fn send_test(state: &AppState, to: &str) -> MailResult<()> {
	send(
		state,
		to,
		&format!("{APP_NAME} SMTP test"),
		"SMTP is configured correctly.",
	)
	.await
}

/// A broken mail setup locks nobody out, but a refused message must not: anyone holding a password could otherwise throttle the
/// panel's mail account on purpose and skip the emailed code.
#[derive(Debug, thiserror::Error)]
pub enum MailError {
	#[error("SMTP is not configured")]
	NotConfigured,
	#[error("{0}")]
	Setup(String),
	#[error("{0}")]
	Refused(String),
}

impl MailError {
	pub fn is_setup(&self) -> bool {
		matches!(self, Self::NotConfigured | Self::Setup(_))
	}
}

impl From<MailError> for ApiError {
	fn from(error: MailError) -> Self {
		match error {
			MailError::NotConfigured => CommonError::Invalid(error.to_string()).into(),
			MailError::Setup(reason) | MailError::Refused(reason) => ApiError::Upstream(reason),
		}
	}
}

pub type MailResult<T> = Result<T, MailError>;

async fn send(state: &AppState, to: &str, subject: &str, body: &str) -> MailResult<()> {
	let smtp = effective_smtp(state)
		.await
		.map_err(|error| MailError::Setup(error.to_string()))?
		.ok_or(MailError::NotConfigured)?;
	let message = Message::builder()
		.from(parse_mailbox(&smtp.from, "sender").map_err(MailError::Setup)?)
		.to(parse_mailbox(to, "recipient").map_err(MailError::Refused)?)
		.subject(subject)
		.header(ContentType::TEXT_PLAIN)
		.body(body.to_owned())
		.map_err(|e| MailError::Refused(format!("the email could not be built: {e}")))?;
	transport(&smtp)?.send(message).await.map_err(|error| classify(&smtp, &error))?;
	Ok(())
}

fn parse_mailbox(address: &str, role: &str) -> Result<Mailbox, String> {
	address
		.parse()
		.map_err(|e| format!("the {role} address \"{address}\" is not valid: {e}"))
}

fn transport(smtp: &SmtpConfig) -> MailResult<AsyncSmtpTransport<Tokio1Executor>> {
	let builder = match smtp.tls {
		SmtpTls::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host),
		SmtpTls::Starttls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host),
		SmtpTls::None => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host)),
	}
	.map_err(|e| MailError::Setup(format!("\"{}\" is not a usable SMTP host: {e}", smtp.host)))?;
	let builder = builder.port(smtp.port).timeout(Some(SMTP_TIMEOUT));
	let builder = match (&smtp.username, &smtp.password) {
		(Some(user), Some(pass)) => builder.credentials(Credentials::new(user.clone(), pass.clone())),
		_ => builder,
	};
	Ok(builder.build())
}

fn classify(smtp: &SmtpConfig, error: &lettre::transport::smtp::Error) -> MailError {
	let server = format!("{}:{}", smtp.host, smtp.port);
	let code = error.status().map(|code| code.to_string());
	let (hint, setup) = if error.is_timeout() {
		(format!("the mail server at {server} did not answer in time"), true)
	} else if error.is_tls() {
		(format!("the secure connection to {server} failed, check the encryption setting and the port"), true)
	} else if let Some(code) = code.as_deref() {
		match code {
			"530" | "534" | "535" if error.is_permanent() => (format!("{server} refused the username or password"), true),
			"454" => (format!("{server} refused the username or password for now"), false),
			"550" | "551" | "553" | "554" if error.is_permanent() => {
				(format!("{server} refused the sender or recipient address"), false)
			}
			_ if error.is_transient() => (format!("{server} refused the message for now"), false),
			_ => (format!("{server} rejected the message"), false),
		}
	} else {
		(format!("could not reach the mail server at {server}"), true)
	};
	let reason = format!("{hint} ({error})");
	if setup { MailError::Setup(reason) } else { MailError::Refused(reason) }
}

#[cfg(test)]
mod tests {
	use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
	use tokio::net::TcpListener;

	use super::*;

	fn config(port: u16, credentials: bool) -> SmtpConfig {
		SmtpConfig {
			host: "127.0.0.1".into(),
			port,
			username: credentials.then(|| "panel".into()),
			password: credentials.then(|| "wrong".into()),
			from: "Obsidian <panel@example.com>".into(),
			tls: SmtpTls::None,
		}
	}

	async fn deliver(smtp: &SmtpConfig) -> MailError {
		let message = Message::builder()
			.from(parse_mailbox(&smtp.from, "sender").unwrap())
			.to(parse_mailbox("admin@example.com", "recipient").unwrap())
			.body(String::from("hi"))
			.unwrap();
		let error = transport(smtp).unwrap().send(message).await.unwrap_err();
		classify(smtp, &error)
	}

	async fn fake_server(refuse: &'static str, reply: &'static [u8]) -> u16 {
		let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
		let port = listener.local_addr().unwrap().port();
		tokio::spawn(async move {
			let (stream, _) = listener.accept().await.unwrap();
			let (read, mut write) = stream.into_split();
			let mut lines = BufReader::new(read).lines();
			write.write_all(b"220 test\r\n").await.unwrap();
			while let Ok(Some(line)) = lines.next_line().await {
				let reply: &[u8] = match line.split(' ').next().unwrap_or("") {
					command if command == refuse => reply,
					"EHLO" => b"250-test\r\n250 AUTH PLAIN LOGIN\r\n",
					"AUTH" => b"235 ok\r\n",
					_ => b"250 ok\r\n",
				};
				write.write_all(reply).await.unwrap();
			}
		});
		port
	}

	#[tokio::test]
	async fn an_unreachable_server_is_named() {
		let port = TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
		let error = deliver(&config(port, false)).await;
		assert!(error.is_setup());
		assert!(error.to_string().starts_with(&format!("could not reach the mail server at 127.0.0.1:{port}")), "{error}");
	}

	#[tokio::test]
	async fn a_refused_login_carries_the_servers_reply() {
		let port = fake_server("AUTH", b"535 5.7.8 Username and Password not accepted\r\n").await;
		let error = deliver(&config(port, true)).await;
		assert!(error.is_setup());
		let reason = error.to_string();
		assert!(reason.contains("refused the username or password"), "{reason}");
		assert!(reason.contains("Username and Password not accepted"), "{reason}");
	}

	#[tokio::test]
	async fn a_throttled_sender_is_not_a_setup_failure() {
		let port = fake_server("MAIL", b"451 4.7.1 Sending rate exceeded\r\n").await;
		let error = deliver(&config(port, true)).await;
		assert!(!error.is_setup());
		assert!(error.to_string().contains("Sending rate exceeded"), "{error}");

		let port = fake_server("MAIL", b"550 5.4.5 Daily sending quota exceeded\r\n").await;
		assert!(!deliver(&config(port, true)).await.is_setup());
	}
}
