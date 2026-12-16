use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use obsidian_common::{CommonError, Result, TaskHandle, installer_env};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;

use super::ftb;
use super::scripts::installed_scripts;

const RUN_LIMIT: Duration = Duration::from_secs(60 * 60);
const LOG_PATH: [&str; 2] = ["logs", "bootstrap.log"];
const SCRIPT_PROGRESS: f32 = 0.3;
const INSTALLER_PROGRESS: f32 = 0.6;
const LINE_CHARS: usize = 160;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy)]
enum Shell {
	Sh,
	Bash,
	Cmd,
}

pub async fn run_script(dir: &Path, java: &Path, task: &TaskHandle) -> Result<()> {
	let (name, shell) = pick_script(&installed_scripts(dir))?;
	let mut command = shell_command(shell, name);
	command.current_dir(dir);
	run_child(command, java, dir, name, SCRIPT_PROGRESS, task).await
}

pub async fn run_installers(dir: &Path, java: &Path, task: &TaskHandle) -> Result<bool> {
	let script_text = script_text(dir).await;
	let Some(installer) = ftb::find_installer(dir, &script_text)? else {
		return Ok(false);
	};
	make_executable(&dir.join(&installer.file)).await?;
	let mut command = Command::new(dir.join(&installer.file));
	command.args(ftb::args(&installer, dir)).current_dir(dir);
	run_child(command, java, dir, &installer.file, INSTALLER_PROGRESS, task).await?;
	Ok(true)
}

fn pick_script(installed: &[&'static str]) -> Result<(&'static str, Shell)> {
	let has = |name: &str| installed.contains(&name);
	if cfg!(windows) {
		if has("install.bat") {
			return Ok(("install.bat", Shell::Cmd));
		}
		if has("install.cmd") {
			return Ok(("install.cmd", Shell::Cmd));
		}
		if has("install.sh") {
			return Ok(("install.sh", Shell::Bash));
		}
	} else if has("install.sh") {
		return Ok(("install.sh", Shell::Sh));
	}
	let message = if installed.is_empty() {
		"no install script was found"
	} else {
		"the install script in this server is for another operating system"
	};
	Err(CommonError::Invalid(message.into()))
}

fn shell_command(shell: Shell, script: &str) -> Command {
	match shell {
		Shell::Sh => {
			let mut command = Command::new("sh");
			command.arg(script);
			command
		}
		Shell::Bash => {
			let mut command = Command::new("bash");
			command.arg(script);
			command
		}
		Shell::Cmd => {
			let mut command = Command::new("cmd");
			command.args(["/C", script]);
			command
		}
	}
}

async fn script_text(dir: &Path) -> String {
	let mut text = String::new();
	for name in installed_scripts(dir) {
		if let Ok(part) = tokio::fs::read_to_string(dir.join(name)).await {
			text.push_str(&part);
			text.push('\n');
		}
	}
	text
}

#[cfg(unix)]
async fn make_executable(path: &Path) -> Result<()> {
	use std::os::unix::fs::PermissionsExt;
	tokio::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).await?;
	Ok(())
}

#[cfg(not(unix))]
async fn make_executable(_path: &Path) -> Result<()> {
	Ok(())
}

async fn run_child(
	mut command: Command,
	java: &Path,
	dir: &Path,
	label: &str,
	progress: f32,
	task: &TaskHandle,
) -> Result<()> {
	command
		.env_clear()
		.envs(installer_env())
		.stdin(Stdio::null())
		.stdout(Stdio::piped())
		.stderr(Stdio::piped())
		.kill_on_drop(true);
	apply_java_env(&mut command, java)?;
	#[cfg(windows)]
	command.creation_flags(CREATE_NO_WINDOW);
	let mut child = command.spawn().map_err(|error| spawn_error(&error, label))?;
	let mut log = open_log(dir, label).await?;
	let (sender, mut lines) = mpsc::unbounded_channel::<String>();
	if let Some(stdout) = child.stdout.take() {
		tokio::spawn(pump(stdout, sender.clone()));
	}
	if let Some(stderr) = child.stderr.take() {
		tokio::spawn(pump(stderr, sender.clone()));
	}
	drop(sender);
	let outcome = tokio::time::timeout(RUN_LIMIT, async {
		let (status, ()) = tokio::join!(child.wait(), forward(&mut lines, &mut log, progress, task));
		status
	})
	.await;
	let status = match outcome {
		Ok(status) => status?,
		Err(_) => {
			let _ = child.start_kill();
			return Err(CommonError::Other(format!("{label} ran longer than {} minutes", RUN_LIMIT.as_secs() / 60)));
		}
	};
	log.flush().await?;
	if status.success() {
		Ok(())
	} else {
		Err(CommonError::Other(exit_message(label, status)))
	}
}

fn apply_java_env(command: &mut Command, java: &Path) -> Result<()> {
	let Some(bin) = java.parent() else {
		return Ok(());
	};
	if let Some(home) = bin.parent() {
		command.env("JAVA_HOME", home);
	}
	let mut paths = vec![bin.to_path_buf()];
	if let Some(existing) = std::env::var_os("PATH") {
		paths.extend(std::env::split_paths(&existing));
	}
	let joined = std::env::join_paths(paths).map_err(|error| CommonError::Other(error.to_string()))?;
	command.env("PATH", joined);
	Ok(())
}

fn spawn_error(error: &std::io::Error, label: &str) -> CommonError {
	if error.kind() == std::io::ErrorKind::NotFound && label.ends_with(".sh") {
		return CommonError::Conflict("install.sh needs a POSIX shell; install Git for Windows or WSL".into());
	}
	CommonError::Other(format!("could not start {label}: {error}"))
}

fn exit_message(label: &str, status: ExitStatus) -> String {
	match status.code() {
		Some(code) => format!("{label} exited with code {code}; see logs/bootstrap.log"),
		None => format!("{label} was stopped; see logs/bootstrap.log"),
	}
}

async fn open_log(dir: &Path, label: &str) -> Result<tokio::fs::File> {
	let logs = dir.join(LOG_PATH[0]);
	tokio::fs::create_dir_all(&logs).await?;
	let mut file = tokio::fs::OpenOptions::new()
		.create(true)
		.append(true)
		.open(logs.join(LOG_PATH[1]))
		.await?;
	file.write_all(format!("== {label} ==\n").as_bytes()).await?;
	Ok(file)
}

async fn pump<R: AsyncRead + Unpin>(reader: R, sender: mpsc::UnboundedSender<String>) {
	let mut lines = BufReader::new(reader).lines();
	while let Ok(Some(line)) = lines.next_line().await {
		if sender.send(line).is_err() {
			break;
		}
	}
}

async fn forward(
	lines: &mut mpsc::UnboundedReceiver<String>,
	log: &mut tokio::fs::File,
	progress: f32,
	task: &TaskHandle,
) {
	while let Some(line) = lines.recv().await {
		let _ = log.write_all(format!("{line}\n").as_bytes()).await;
		task.progress(progress, line.chars().take(LINE_CHARS).collect::<String>());
	}
}
