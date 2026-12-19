use std::collections::BTreeMap;
use std::io::{BufRead, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::InstanceManager;
use obsidian_java::JavaManager;
use obsidian_metrics::MetricsStore;
use obsidian_net::UpnpManager;
use obsidian_runner::{DATA_DIR_ENV, RunState, RunnerClient, RunnerConfig, RunnerMsg};

const CHILD_FLAG: &str = "OBSIDIAN_READINESS_TEST_CHILD";
const PORT_ENV: &str = "OBSIDIAN_READINESS_TEST_PORT";
const INSTANCE: i64 = 1;
const STATUS: &str = r#"{"version":{"name":"Proxy","protocol":769},"players":{"max":100,"online":0},"description":"A proxy"}"#;

fn varint(mut value: usize, out: &mut Vec<u8>) {
	loop {
		let byte = (value & 0x7F) as u8;
		value >>= 7;
		if value == 0 {
			out.push(byte);
			return;
		}
		out.push(byte | 0x80);
	}
}

fn answer(mut socket: TcpStream) {
	let mut request = [0u8; 64];
	let _ = socket.read(&mut request);
	let mut body = vec![0x00];
	varint(STATUS.len(), &mut body);
	body.extend_from_slice(STATUS.as_bytes());
	let mut packet = Vec::new();
	varint(body.len(), &mut packet);
	packet.extend(body);
	let _ = socket.write_all(&packet);
}

/// A server that never prints the "Done (" line but answers status pings, as proxies do.
#[test]
fn silent_child() {
	if std::env::var_os(CHILD_FLAG).is_none() {
		return;
	}
	let port: u16 = std::env::var(PORT_ENV).unwrap().parse().unwrap();
	let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
	std::thread::spawn(move || {
		for socket in listener.incoming().flatten() {
			answer(socket);
		}
	});
	println!("Listening on /127.0.0.1:{port}");
	std::io::stdout().flush().unwrap();
	for line in std::io::stdin().lock().lines() {
		if line.unwrap() == "stop" {
			break;
		}
	}
}

async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
	tokio::time::timeout(Duration::from_secs(15), async {
		while !check().await {
			tokio::time::sleep(Duration::from_millis(100)).await;
		}
	})
	.await
	.unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn runner_state(paths: &Paths) -> Option<RunState> {
	let mut events = RunnerClient::connect(paths, INSTANCE).await.ok()?.subscribe(false).await.ok()?;
	match events.recv().await? {
		RunnerMsg::Status { state, .. } => Some(state),
		_ => None,
	}
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_answers_pings_is_running_without_the_done_line() {
	// A short path, because Unix socket paths are limited to about 100 bytes.
	let temp = tempfile::tempdir().expect("temp dir");
	let dir = temp.path().to_path_buf();
	let paths = Paths::new(&dir).expect("paths");
	let port = TcpListener::bind(("127.0.0.1", 0)).expect("free port").local_addr().expect("address").port();
	let db = Db::open(&paths).await.expect("db");
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'x')").execute(db.pool()).await.expect("user");
	sqlx::query("INSERT INTO instances (id, owner_id, name, loader, mc_version, port, directory) VALUES (?, 1, 'test', 'custom', '1.21.4', ?, ?)")
		.bind(INSTANCE)
		.bind(i64::from(port))
		.bind(paths.instance_dir(INSTANCE).display().to_string())
		.execute(db.pool())
		.await
		.expect("instance");
	let config = RunnerConfig {
		java: std::env::current_exe().expect("test binary path"),
		jvm_args: Vec::new(),
		args: vec!["--exact".into(), "silent_child".into(), "--nocapture".into()],
		cwd: dir.clone(),
		env: BTreeMap::from([(CHILD_FLAG.to_owned(), "1".to_owned()), (PORT_ENV.to_owned(), port.to_string())]),
		console: Default::default(),
		sandbox: None,
	};
	config.save(&paths, INSTANCE).await.expect("save config");
	// SAFETY: this is the only async test in the binary and it is set before any other thread reads the variable.
	unsafe { std::env::set_var(DATA_DIR_ENV, &dir) };
	let runner = tokio::spawn(obsidian_runner::run(INSTANCE, "test-build"));
	eventually("the runner", async || RunnerClient::connect(&paths, INSTANCE).await.is_ok()).await;
	assert_eq!(runner_state(&paths).await, Some(RunState::Starting));

	let bus = EventBus::new();
	let manager = InstanceManager::new(
		db.clone(),
		paths.clone(),
		bus.clone(),
		TaskRegistry::new(bus),
		Arc::new(JavaManager::new(db, paths.clone())),
		Arc::new(UpnpManager::new()),
		MetricsStore::open(&paths.metrics_file()).await.expect("metrics"),
	);
	manager.reattach_all().await.expect("reattach");

	eventually("the panel to see the server running", async || {
		manager.status(INSTANCE).await.expect("status").state == RunState::Running
	})
	.await;
	eventually("the supervisor to see the server running", async || {
		runner_state(&paths).await == Some(RunState::Running)
	})
	.await;

	manager.stop(INSTANCE).await.expect("stop");
	tokio::time::timeout(Duration::from_secs(10), runner).await.expect("runner exit").expect("join").expect("run");
}
