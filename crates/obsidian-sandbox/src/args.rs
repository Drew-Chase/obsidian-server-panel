use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub struct SandboxArgs {
	/// A folder or file the command may read, write and run
	#[arg(long = "rw", value_name = "PATH")]
	pub read_write: Vec<PathBuf>,
	/// A folder or file the command may read and run
	#[arg(long = "ro", value_name = "PATH")]
	pub read_only: Vec<PathBuf>,
	/// A TCP port the command may listen on. On Linux 6.7 and later it can name no other port, only ask for a free one
	#[arg(long = "bind-tcp", value_name = "PORT")]
	pub bind_tcp: Vec<u16>,
	/// The program to run, then its arguments
	#[arg(last = true, required = true, value_name = "COMMAND")]
	pub command: Vec<OsString>,
}
