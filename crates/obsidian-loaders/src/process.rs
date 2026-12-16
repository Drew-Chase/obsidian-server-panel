use std::process::ExitStatus;

use obsidian_common::Result;
use process_wrap::tokio::{ChildWrapper, CommandWrap};
use tokio::process::{ChildStderr, ChildStdout, Command};

/// An installer and everything it starts. Dropping it before it has finished stops all of them, so a cancelled install
/// doesn't leave Maven or a script's children running.
pub(crate) struct ProcessTree {
	child: Box<dyn ChildWrapper>,
	running: bool,
}

impl ProcessTree {
	pub fn spawn(command: Command) -> std::io::Result<Self> {
		let mut command = CommandWrap::from(command);
		#[cfg(unix)]
		command.wrap(process_wrap::tokio::ProcessGroup::leader());
		#[cfg(windows)]
		{
			const CREATE_NO_WINDOW: u32 = 0x0800_0000;
			command.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
			command.wrap(process_wrap::tokio::JobObject);
		}
		Ok(Self { child: command.spawn()?, running: true })
	}

	pub fn stdout(&mut self) -> Option<ChildStdout> {
		self.child.stdout().take()
	}

	pub fn stderr(&mut self) -> Option<ChildStderr> {
		self.child.stderr().take()
	}

	pub async fn wait(&mut self) -> Result<ExitStatus> {
		let status = self.child.wait().await?;
		self.running = false;
		Ok(status)
	}
}

impl Drop for ProcessTree {
	fn drop(&mut self) {
		if self.running {
			let _ = self.child.start_kill();
		}
	}
}

#[cfg(all(test, unix))]
mod tests {
	use std::process::Stdio;
	use std::time::Duration;

	use super::*;

	#[tokio::test]
	async fn dropping_stops_the_children_too() {
		let dir = tempfile::tempdir().unwrap();
		let marker = dir.path().join("marker");
		let mut command = Command::new("sh");
		command.arg("-c").arg("(sleep 0.4; touch \"$0\") & wait").arg(&marker).stdout(Stdio::null());
		let tree = ProcessTree::spawn(command).unwrap();
		tokio::time::sleep(Duration::from_millis(100)).await;
		drop(tree);
		tokio::time::sleep(Duration::from_millis(600)).await;
		assert!(!marker.exists());
	}

	#[tokio::test]
	async fn reports_the_exit_status() {
		let mut command = Command::new("sh");
		command.args(["-c", "exit 3"]);
		assert_eq!(ProcessTree::spawn(command).unwrap().wait().await.unwrap().code(), Some(3));
	}
}
