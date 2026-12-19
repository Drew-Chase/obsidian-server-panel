use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const SUBCOMMAND: &str = "sandbox-exec";

/// Shared libraries, certificates, DNS and time zone settings, and the kernel's views of the process. `/bin` is its own
/// folder on distributions without a merged `/usr`, and `/nix/store` holds every library on NixOS.
const SYSTEM_READ_ONLY: &[&str] = &["/usr", "/lib", "/lib32", "/lib64", "/libx32", "/bin", "/etc", "/proc", "/sys", "/nix/store"];
const DEVICES: &[&str] = &["/dev/null", "/dev/zero", "/dev/random", "/dev/urandom", "/dev/shm"];
/// Read through `/etc` but often linked elsewhere, such as `resolv.conf` into `/run` under systemd-resolved. Only the
/// file itself is added, never the folder it sits in.
const LINKED_CONFIG: &[&str] = &["/etc/resolv.conf", "/etc/hosts", "/etc/localtime", "/etc/nsswitch.conf"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxSpec {
	/// The executable with the `sandbox-exec` subcommand: the panel's own binary.
	pub launcher: PathBuf,
	pub read_write: Vec<PathBuf>,
	pub read_only: Vec<PathBuf>,
	/// TCP ports the server may listen on. Every other bind is refused where the kernel supports it.
	pub bind_tcp: Vec<u16>,
}

pub struct ServerConfinement<'a> {
	pub launcher: PathBuf,
	pub server_dir: &'a Path,
	pub tmp_dir: &'a Path,
	/// The Java executable. `None` for programs inside the server folder, such as Bedrock Dedicated Server.
	pub java: Option<&'a Path>,
	pub bind_tcp: Vec<u16>,
}

impl SandboxSpec {
	/// A server may write only to its own folder and temporary folder, and read only the system and its Java runtime.
	/// Symbolic links inside the server folder are not followed here: the server can create them, so following them
	/// would let it choose what it may reach on its next start.
	pub fn for_server(server: ServerConfinement<'_>) -> io::Result<Self> {
		let mut read_write = vec![std::path::absolute(server.server_dir)?, std::path::absolute(server.tmp_dir)?];
		read_write.extend(DEVICES.iter().map(PathBuf::from));
		let mut read_only: Vec<PathBuf> = SYSTEM_READ_ONLY.iter().map(PathBuf::from).collect();
		if let Some(java) = server.java {
			read_only.push(java_home(java)?);
		}
		for config in LINKED_CONFIG {
			if let Ok(target) = std::fs::canonicalize(config)
				&& !read_only.iter().any(|root| target.starts_with(root))
			{
				read_only.push(target);
			}
		}
		read_write.retain(|path| path.exists());
		read_only.retain(|path| path.exists());
		let mut bind_tcp = server.bind_tcp;
		bind_tcp.sort_unstable();
		bind_tcp.dedup();
		Ok(Self { launcher: server.launcher, read_write, read_only, bind_tcp })
	}

	/// The arguments for [`Self::launcher`] that run `program` confined. The program's own arguments follow them.
	pub fn args(&self, program: &Path) -> Vec<OsString> {
		let mut args = vec![OsString::from(SUBCOMMAND)];
		args.extend(self.read_write.iter().map(|path| flag("--rw=", path.as_os_str())));
		args.extend(self.read_only.iter().map(|path| flag("--ro=", path.as_os_str())));
		args.extend(self.bind_tcp.iter().map(|port| OsString::from(format!("--bind-tcp={port}"))));
		args.push("--".into());
		args.push(program.into());
		args
	}
}

fn flag(name: &str, value: &std::ffi::OsStr) -> OsString {
	let mut flag = OsString::from(name);
	flag.push(value);
	flag
}

/// `<home>/bin/java`, after following the links distributions put in `/usr/bin`. A runtime is never given `/`, which
/// would open the whole disk: one too close to the root gets only its own folder, or only the executable.
fn java_home(java: &Path) -> io::Result<PathBuf> {
	let real = std::fs::canonicalize(java).or_else(|_| std::path::absolute(java))?;
	let home = real.ancestors().skip(1).take(2).filter(|dir| dir.parent().is_some()).last().unwrap_or(&real);
	Ok(home.to_path_buf())
}

#[cfg(test)]
mod tests {
	use std::path::PathBuf;

	use clap::Parser;

	use super::{SandboxSpec, ServerConfinement, java_home};
	use crate::SandboxArgs;

	#[derive(Parser)]
	struct Cli {
		#[command(subcommand)]
		command: Command,
	}

	#[derive(clap::Subcommand)]
	enum Command {
		SandboxExec(SandboxArgs),
	}

	#[test]
	fn the_arguments_parse_back_into_the_same_rules() {
		let spec = SandboxSpec {
			launcher: PathBuf::from("/opt/obsidian/obsidian"),
			read_write: vec![PathBuf::from("/srv/data/instances/1"), PathBuf::from("/srv/-odd name")],
			read_only: vec![PathBuf::from("/usr")],
			bind_tcp: vec![25565, 25600],
		};
		let mut argv = vec!["obsidian".into()];
		argv.extend(spec.args(&PathBuf::from("/usr/bin/java")));
		argv.extend(["-jar".into(), "server.jar".into(), "--nogui".into()]);
		let Command::SandboxExec(args) = Cli::try_parse_from(argv).expect("parses").command;
		assert_eq!(args.read_write, spec.read_write);
		assert_eq!(args.read_only, spec.read_only);
		assert_eq!(args.bind_tcp, spec.bind_tcp);
		assert_eq!(args.command, ["/usr/bin/java", "-jar", "server.jar", "--nogui"]);
	}

	#[test]
	fn a_server_gets_its_folders_and_runtime_but_not_their_parents() {
		let data = tempfile::tempdir().unwrap();
		let server = data.path().join("instances").join("7");
		let tmp = data.path().join("runners").join("7.tmp");
		let java = data.path().join("java").join("runtime").join("bin").join("java");
		for dir in [&server, &tmp, &java.parent().unwrap().to_path_buf()] {
			std::fs::create_dir_all(dir).unwrap();
		}
		std::fs::write(&java, b"").unwrap();
		let spec = SandboxSpec::for_server(ServerConfinement {
			launcher: PathBuf::from("/opt/obsidian/obsidian"),
			server_dir: &server,
			tmp_dir: &tmp,
			java: Some(&java),
			bind_tcp: vec![25600, 25565, 25565],
		})
		.unwrap();
		assert_eq!(spec.read_write[..2], [server, tmp]);
		let home = std::fs::canonicalize(data.path().join("java").join("runtime")).unwrap();
		assert!(spec.read_only.contains(&home));
		assert!(!spec.read_only.iter().chain(&spec.read_write).any(|path| path == data.path()));
		assert_eq!(spec.bind_tcp, [25565, 25600]);
	}

	#[test]
	fn a_runtime_at_the_root_does_not_open_the_whole_disk() {
		let root = tempfile::tempdir().unwrap();
		let java = root.path().join("java");
		std::fs::write(&java, b"").unwrap();
		assert_eq!(java_home(&java).unwrap(), std::fs::canonicalize(root.path()).unwrap().parent().unwrap());
		assert_eq!(java_home(&PathBuf::from("/obsidian-missing/java")).unwrap(), PathBuf::from("/obsidian-missing"));
		assert_eq!(java_home(&PathBuf::from("/obsidian-missing-java")).unwrap(), PathBuf::from("/obsidian-missing-java"));
	}
}
