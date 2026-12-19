use chrono::{DateTime, Utc};
use serde::Deserialize;

use super::*;

#[allow(dead_code, reason = "the fields only exist to mirror the old wire format")]
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyClientMsg {
	Command { line: String },
	Stop { timeout_secs: u64 },
	Kill,
	Status,
	Subscribe { backlog: bool },
}

#[allow(dead_code, reason = "the fields only exist to mirror the old wire format")]
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyRunnerMsg {
	Backlog { lines: Vec<String> },
	Line { text: String },
	Status { state: RunState, pid: Option<u32>, started_at: Option<DateTime<Utc>> },
	Exited { code: Option<i32> },
}

fn json<T: Serialize>(message: &T) -> String {
	String::from_utf8(encode(message).expect("encode")).expect("utf-8")
}

#[test]
fn legacy_runners_accept_every_message_the_panel_sends_them() {
	let messages = [
		ClientMsg::Command { line: "say hi".into() },
		ClientMsg::Stop { timeout_secs: 30 },
		ClientMsg::Kill,
		ClientMsg::Status,
		ClientMsg::Subscribe { backlog: true, protocol: PROTOCOL_VERSION },
	];
	for message in messages.iter().filter(|message| message.min_protocol() == LEGACY_PROTOCOL) {
		let decoded: LegacyClientMsg = serde_json::from_str(json(message).trim_end()).expect("a legacy runner decodes it");
		if let (ClientMsg::Subscribe { backlog, .. }, LegacyClientMsg::Subscribe { backlog: legacy }) = (message, &decoded) {
			assert_eq!(backlog, legacy);
		}
	}
}

#[test]
fn status_from_a_legacy_runner_carries_no_runner_info() {
	let line = r#"{"type":"status","state":"running","pid":42,"started_at":null}"#;
	let message: RunnerMsg = serde_json::from_str(line).expect("decode");
	assert!(matches!(message, RunnerMsg::Status { state: RunState::Running, pid: Some(42), runner: None, .. }));
}

#[test]
fn subscribe_from_a_legacy_panel_counts_as_the_legacy_protocol() {
	let message: ClientMsg = serde_json::from_str(r#"{"type":"subscribe","backlog":false}"#).expect("decode");
	assert!(matches!(message, ClientMsg::Subscribe { backlog: false, protocol: LEGACY_PROTOCOL }));
}

#[test]
fn legacy_panels_read_status_from_a_versioned_runner() {
	let status = RunnerMsg::Status {
		state: RunState::Starting,
		pid: Some(7),
		started_at: None,
		runner: Some(RunnerInfo { protocol: PROTOCOL_VERSION, build: "1.2.3".into(), sandboxed: true }),
	};
	let decoded: LegacyRunnerMsg = serde_json::from_str(json(&status).trim_end()).expect("a legacy panel decodes it");
	assert!(matches!(decoded, LegacyRunnerMsg::Status { state: RunState::Starting, pid: Some(7), .. }));
}

#[tokio::test]
async fn messages_this_build_does_not_know_are_skipped() {
	let stream = b"{\"type\":\"hello_from_the_future\"}\nnot json\n{\"type\":\"line\",\"text\":\"kept\"}\n";
	let mut reader = tokio::io::BufReader::new(&stream[..]);
	let message: Option<RunnerMsg> = read_message(&mut reader).await.expect("read");
	assert!(matches!(message, Some(RunnerMsg::Line { text }) if text == "kept"));
	let end: Option<RunnerMsg> = read_message(&mut reader).await.expect("read");
	assert!(end.is_none());
}

#[test]
fn runners_from_before_isolation_count_as_unconfined() {
	let line = r#"{"type":"status","state":"running","pid":42,"started_at":null,"runner":{"protocol":2,"build":"0.3.4"}}"#;
	let message: RunnerMsg = serde_json::from_str(line).expect("decode");
	assert!(matches!(message, RunnerMsg::Status { runner: Some(RunnerInfo { protocol: 2, sandboxed: false, .. }), .. }));
}
