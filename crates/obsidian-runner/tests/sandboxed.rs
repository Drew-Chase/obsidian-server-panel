//! Runs a server through the runner with a sandbox, the way the panel does on Linux: the runner starts this binary as
//! `sandbox-exec`, which confines itself and becomes the fake server. A custom harness, so this binary can be both.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::time::Duration;

use clap::Parser;
use obsidian_common::Paths;
use obsidian_runner::{ClientMsg, DATA_DIR_ENV, RunnerClient, RunnerConfig, RunnerMsg};
use obsidian_sandbox::{SUBCOMMAND, SandboxArgs, SandboxSpec, ServerConfinement, Support};
use tokio::sync::mpsc::Receiver;

const SERVER: &str = "--fake-server";
const INSTANCE: i64 = 4343;

#[derive(Parser)]
struct Cli {
	#[command(subcommand)]
	command: Sub,
}

#[derive(clap::Subcommand)]
enum Sub {
	SandboxExec(SandboxArgs),
}

fn main() {
	let args: Vec<OsString> = std::env::args_os().collect();
	match args.get(1).and_then(|arg| arg.to_str()) {
		Some(SUBCOMMAND) => {
			let Sub::SandboxExec(sandbox) = Cli::parse_from(&args).command;
			let error = obsidian_sandbox::exec(sandbox);
			eprintln!("{error}: {:?}", std::error::Error::source(&error));
			std::process::exit(126);
		}
		Some(SERVER) => fake_server(&args[2]),
		_ if !Support::current().filesystem() => println!("test sandboxed_runner ... ignored, no usable Landlock here"),
		_ => {
			let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("runtime");
			runtime.block_on(sandboxed_runner());
			println!("test sandboxed_runner ... ok");
		}
	}
}

fn fake_server(outside: &OsString) {
	use std::io::{BufRead, Write};
	println!("inside:{}", std::fs::write("inside.txt", "x").is_ok());
	println!("outside:{}", std::fs::write(outside, "x").is_ok());
	println!("Done (0.1s)");
	std::io::stdout().flush().unwrap();
	for line in std::io::stdin().lock().lines() {
		if line.unwrap() == "stop" {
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

fn lines(message: &RunnerMsg) -> Vec<String> {
	match message {
		RunnerMsg::Line { text } => vec![text.clone()],
		RunnerMsg::Backlog { lines } => lines.clone(),
		_ => Vec::new(),
	}
}

async fn sandboxed_runner() {
	let temp = tempfile::tempdir().expect("temp dir");
	let dir = temp.path().to_path_buf();
	let paths = Paths::new(&dir).expect("paths");
	let server = paths.instances_dir.join(INSTANCE.to_string());
	let tmp = paths.runners_dir.join(format!("{INSTANCE}.tmp"));
	std::fs::create_dir_all(&server).expect("server folder");
	std::fs::create_dir_all(&tmp).expect("temporary folder");
	let outside = dir.join("escape.txt");
	let exe = std::env::current_exe().expect("test binary path");
	let sandbox = SandboxSpec::for_server(ServerConfinement {
		launcher: exe.clone(),
		server_dir: &server,
		tmp_dir: &tmp,
		java: Some(&exe),
		bind_tcp: Vec::new(),
	})
	.expect("sandbox");
	let config = RunnerConfig {
		java: exe,
		jvm_args: Vec::new(),
		args: vec![SERVER.into(), outside.to_string_lossy().into_owned()],
		cwd: server.clone(),
		env: BTreeMap::new(),
		console: Default::default(),
		sandbox: Some(sandbox),
	};
	config.save(&paths, INSTANCE).await.expect("save config");

	// SAFETY: set before the runner starts, and nothing else in this binary reads the environment.
	unsafe { std::env::set_var(DATA_DIR_ENV, &dir) };
	let runner = tokio::spawn(obsidian_runner::run(INSTANCE, "test-build"));
	let mut events = loop {
		if let Ok(client) = RunnerClient::connect(&paths, INSTANCE).await {
			break client.subscribe(true).await.expect("subscribe");
		}
		tokio::time::sleep(Duration::from_millis(50)).await;
	};

	next_until(&mut events, |m| matches!(m, RunnerMsg::Status { runner: Some(info), .. } if info.sandboxed)).await;
	let mut console = Vec::new();
	next_until(&mut events, |m| {
		console.extend(lines(m));
		console.iter().any(|line| line.starts_with("Done ("))
	})
	.await;
	assert!(console.iter().any(|line| line == "inside:true"), "the server could not write its folder: {console:?}");
	assert!(console.iter().any(|line| line == "outside:false"), "the server wrote outside its folder: {console:?}");
	assert!(server.join("inside.txt").is_file());
	assert!(!outside.exists(), "the server wrote outside its folder");

	let mut stop = RunnerClient::connect(&paths, INSTANCE).await.expect("connect");
	stop.send(&ClientMsg::Stop { timeout_secs: 5 }).await.expect("send stop");
	let exited = next_until(&mut events, |m| matches!(m, RunnerMsg::Exited { .. })).await;
	assert!(matches!(exited, RunnerMsg::Exited { code: Some(0) }), "{exited:?}");
	tokio::time::timeout(Duration::from_secs(10), runner).await.expect("runner exit").expect("join").expect("run");
}
