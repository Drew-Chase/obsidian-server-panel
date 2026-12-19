use std::collections::BTreeMap;
use std::time::Duration;

use obsidian_common::Paths;
use obsidian_runner::{ClientMsg, DATA_DIR_ENV, PROTOCOL_VERSION, RunState, RunnerClient, RunnerConfig, RunnerMsg};
use tokio::sync::mpsc::Receiver;

const CHILD_FLAG: &str = "OBSIDIAN_RUNNER_TEST_CHILD";
const SECRET: &str = "OBSIDIAN_ADMIN_PASSWORD";
const INSTANCE: i64 = 4242;

#[test]
fn echo_child() {
	if std::env::var_os(CHILD_FLAG).is_none() {
		return;
	}
	use std::io::{BufRead, Write};
	println!("secret:{}", std::env::var_os(SECRET).is_some());
	println!("Done (0.1s)");
	std::io::stdout().flush().unwrap();
	for line in std::io::stdin().lock().lines() {
		let line = line.unwrap();
		println!("got:{line}");
		std::io::stdout().flush().unwrap();
		if line == "stop" {
			break;
		}
	}
}

async fn next_until(rx: &mut Receiver<RunnerMsg>, mut matches: impl FnMut(&RunnerMsg) -> bool) -> RunnerMsg {
	tokio::time::timeout(Duration::from_secs(10), async {
		loop {
			let message = rx.recv().await.expect("runner stream closed early");
			if matches(&message) {
				return message;
			}
		}
	})
	.await
	.expect("timed out waiting for runner message")
}

#[tokio::test(flavor = "multi_thread")]
async fn runner_round_trip() {
	// A short path, because Unix socket paths are limited to about 100 bytes.
	let temp = tempfile::tempdir().expect("temp dir");
	let dir = temp.path().to_path_buf();
	let paths = Paths::new(&dir).expect("paths");
	let config = RunnerConfig {
		java: std::env::current_exe().expect("test binary path"),
		jvm_args: Vec::new(),
		args: vec!["--exact".into(), "echo_child".into(), "--nocapture".into()],
		cwd: dir.clone(),
		env: BTreeMap::from([(CHILD_FLAG.to_owned(), "1".to_owned())]),
		console: Default::default(),
		sandbox: None,
	};
	config.save(&paths, INSTANCE).await.expect("save config");
	std::fs::write(paths.runners_dir.join(format!("{INSTANCE}.sock")), b"").expect("stale socket");

	// SAFETY: this is the only test in the binary and both are set before any other thread reads them.
	unsafe {
		std::env::set_var(DATA_DIR_ENV, &dir);
		std::env::set_var(SECRET, "hunter2");
	}
	let runner = tokio::spawn(obsidian_runner::run(INSTANCE, "test-build"));

	let mut events = loop {
		if let Ok(client) = RunnerClient::connect(&paths, INSTANCE).await {
			break client.subscribe(true).await.expect("subscribe");
		}
		tokio::time::sleep(Duration::from_millis(50)).await;
	};
	next_until(&mut events, |m| {
		matches!(m, RunnerMsg::Status { runner: Some(info), .. } if info.protocol == PROTOCOL_VERSION && info.build == "test-build")
	})
	.await;
	next_until(&mut events, |m| match m {
		RunnerMsg::Line { text } => text.contains("Done ("),
		RunnerMsg::Backlog { lines } => lines.iter().any(|text| text.contains("Done (")),
		_ => false,
	})
	.await;

	let mut console = RunnerClient::connect(&paths, INSTANCE).await.expect("connect").subscribe(true).await.expect("subscribe");
	let backlog = next_until(&mut console, |m| matches!(m, RunnerMsg::Backlog { .. })).await;
	assert!(
		matches!(&backlog, RunnerMsg::Backlog { lines } if lines.iter().any(|line| line.ends_with("secret:false"))),
		"panel secrets must not reach the server: {backlog:?}"
	);

	let mut command = RunnerClient::connect(&paths, INSTANCE).await.expect("connect");
	command.send(&ClientMsg::Command { line: "hello".into() }).await.expect("send command");
	next_until(&mut events, |m| matches!(m, RunnerMsg::Line { text } if text == "got:hello")).await;

	let mut stop = RunnerClient::connect(&paths, INSTANCE).await.expect("connect");
	stop.send(&ClientMsg::Stop { timeout_secs: 5 }).await.expect("send stop");
	next_until(&mut events, |m| matches!(m, RunnerMsg::Status { state: RunState::Stopped, .. })).await;
	let exited = next_until(&mut events, |m| matches!(m, RunnerMsg::Exited { .. })).await;
	assert!(matches!(exited, RunnerMsg::Exited { code: Some(0) }));

	tokio::time::timeout(Duration::from_secs(10), runner).await.expect("runner exit").expect("join").expect("run");
	assert!(!RunnerConfig::path(&paths, INSTANCE).with_extension("pid").exists());
}
