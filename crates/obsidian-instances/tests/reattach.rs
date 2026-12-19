use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;

use obsidian_common::{EventBus, Paths, TaskRegistry};
use obsidian_db::Db;
use obsidian_instances::{InstanceManager, RunnerVersion};
use obsidian_metrics::MetricsStore;
use obsidian_java::JavaManager;
use obsidian_net::UpnpManager;
use obsidian_runner::{DATA_DIR_ENV, PROTOCOL_VERSION, RunnerClient, RunnerConfig};

const CHILD_FLAG: &str = "OBSIDIAN_REATTACH_TEST_CHILD";
const INSTANCE: i64 = 1;

#[test]
fn echo_child() {
	if std::env::var_os(CHILD_FLAG).is_none() {
		return;
	}
	println!("Done (0.1s)");
	for line in std::io::stdin().lock().lines() {
		let line = line.unwrap();
		println!("got:{line}");
		std::io::stdout().flush().unwrap();
		if line == "stop" {
			break;
		}
	}
}

async fn eventually(what: &str, mut check: impl AsyncFnMut() -> bool) {
	tokio::time::timeout(Duration::from_secs(10), async {
		while !check().await {
			tokio::time::sleep(Duration::from_millis(50)).await;
		}
	})
	.await
	.unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

#[tokio::test(flavor = "multi_thread")]
async fn reattaching_turns_saving_back_on_after_an_interrupted_backup() {
	// macOS caps Unix socket paths at 104 bytes and its temp folder is already long, so /tmp keeps the path short.
	let temp = if cfg!(unix) { tempfile::tempdir_in("/tmp") } else { tempfile::tempdir() }.expect("temp dir");
	let dir = temp.path().to_path_buf();
	let paths = Paths::new(&dir).expect("paths");
	let db = Db::open(&paths).await.expect("db");
	sqlx::query("INSERT INTO users (username, password_hash) VALUES ('owner', 'x')").execute(db.pool()).await.expect("user");
	sqlx::query("INSERT INTO instances (id, owner_id, name, loader, mc_version, directory) VALUES (?, 1, 'test', 'vanilla', '1.21.4', ?)")
		.bind(INSTANCE)
		.bind(paths.instance_dir(INSTANCE).display().to_string())
		.execute(db.pool())
		.await
		.expect("instance");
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
	// SAFETY: this is the only async test in the binary and it is set before any other thread reads the variable.
	unsafe { std::env::set_var(DATA_DIR_ENV, &dir) };
	let runner = tokio::spawn(async {
		let outcome = obsidian_runner::run(INSTANCE, "test-build").await;
		if let Err(error) = &outcome {
			eprintln!("the runner stopped: {error}");
		}
		outcome
	});
	eventually("the runner", async || RunnerClient::connect(&paths, INSTANCE).await.is_ok()).await;

	let marker = paths.runners_dir.join(format!("{INSTANCE}.saves-paused"));
	std::fs::write(&marker, b"").expect("marker");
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
	eventually("the runner version", async || {
		manager.status(INSTANCE).await.expect("status").runner
			== Some(RunnerVersion {
				protocol: PROTOCOL_VERSION,
				build: Some("test-build".into()),
				sandboxed: false,
				isolation_pending: false,
				restart_suggested: false,
			})
	})
	.await;

	assert!(!marker.exists(), "the marker is cleared once saving is back on");
	eventually("save-on", async || {
		manager.console_backlog(INSTANCE, 100).await.expect("console").iter().any(|line| line == "got:save-on")
	})
	.await;

	manager.stop(INSTANCE).await.expect("stop");
	tokio::time::timeout(Duration::from_secs(10), runner).await.expect("runner exit").expect("join").expect("run");
}
