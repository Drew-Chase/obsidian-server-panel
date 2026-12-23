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
	/// TCP ports the server may listen on. Where the kernel supports it, the server can name no other port, though it may
	/// still ask the kernel for any free one.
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
			read_only.push(java_home(java, &[server.server_dir, server.tmp_dir])?);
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

/// Files only a Java runtime image has at its top: `release` (every JDK and Mojang runtime), `lib/modules` (Java 9 and
/// later) or `rt.jar` (Java 8).
const JAVA_HOME_MARKERS: &[&str] = &["release", "lib/modules", "lib/rt.jar", "jre/lib/rt.jar"];

/// The runtime folder of `<home>/bin/java`, after following the links distributions put in `/usr/bin`. Anything that
/// does not look like a runtime, such as a wrapper script in `~/.local/bin`, gets only the executable: its
/// grandparent could be a home folder holding the panel's data. So does a runtime folder that holds the server's own
/// folders, which would open every other server's.
fn java_home(java: &Path, own: &[&Path]) -> io::Result<PathBuf> {
	let real = std::fs::canonicalize(java).or_else(|_| std::path::absolute(java))?;
	let own: Vec<PathBuf> = own.iter().map(|dir| std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())).collect();
	let home = real
		.parent()
		.filter(|bin| bin.file_name().is_some_and(|name| name == "bin"))
		.and_then(Path::parent)
		.filter(|home| home.parent().is_some())
		.filter(|home| JAVA_HOME_MARKERS.iter().any(|marker| home.join(marker).is_file()))
		.filter(|home| !own.iter().any(|dir| dir.starts_with(home)));
	Ok(home.unwrap_or(&real).to_path_buf())
}

#[cfg(test)]
mod tests {
	use std::path::{Path, PathBuf};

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
		let java = runtime(&data.path().join("java").join("runtime"));
		for dir in [&server, &tmp] {
			std::fs::create_dir_all(dir).unwrap();
		}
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
	fn only_the_executable_when_its_folder_is_not_a_runtime() {
		let root = tempfile::tempdir().unwrap();
		let real = |path: &Path| std::fs::canonicalize(path).unwrap();

		let loose = root.path().join("java");
		std::fs::write(&loose, b"").unwrap();
		assert_eq!(java_home(&loose, &[]).unwrap(), real(&loose));

		let home_folder = root.path().join("home");
		let wrapper = home_folder.join(".local").join("bin").join("java");
		std::fs::create_dir_all(wrapper.parent().unwrap()).unwrap();
		std::fs::create_dir_all(home_folder.join(".local").join("lib")).unwrap();
		std::fs::write(&wrapper, b"#!/bin/sh").unwrap();
		assert_eq!(java_home(&wrapper, &[]).unwrap(), real(&wrapper));

		let runtime_home = root.path().join("data");
		let inside = runtime(&runtime_home);
		let server = runtime_home.join("instances").join("1");
		std::fs::create_dir_all(&server).unwrap();
		assert_eq!(java_home(&inside, &[]).unwrap(), real(&runtime_home));
		assert_eq!(java_home(&inside, &[&server]).unwrap(), real(&inside));

		for missing in ["/obsidian-missing/bin/java", "/obsidian-missing-java"] {
			let missing = Path::new(missing);
			assert_eq!(java_home(missing, &[]).unwrap(), std::path::absolute(missing).unwrap());
		}
	}

	fn runtime(home: &Path) -> PathBuf {
		let java = home.join("bin").join("java");
		std::fs::create_dir_all(java.parent().unwrap()).unwrap();
		std::fs::write(&java, b"").unwrap();
		std::fs::write(home.join("release"), b"JAVA_VERSION=\"21\"").unwrap();
		java
	}
}
