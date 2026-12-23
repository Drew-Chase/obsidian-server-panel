//! Starts a probe through `sandbox-exec` the way the runner starts a server, and checks from inside that it can write
//! to its own folder and nowhere else. A custom harness, because the probe must be this binary started as a child.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::Path;
use std::process::Command;

use clap::Parser;
use obsidian_sandbox::{SUBCOMMAND, SandboxArgs, SandboxSpec, ServerConfinement, Support};

const PROBE: &str = "--probe";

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
		Some(PROBE) => std::process::exit(probe(&args[2..])),
		_ => confinement(),
	}
}

fn confinement() {
	let support = Support::current();
	if !support.filesystem() {
		println!("test confinement ... ignored, this kernel has no usable Landlock (ABI {})", support.abi());
		return;
	}
	let root = tempfile::tempdir().expect("temp dir");
	let [server, tmp, outside] = ["server", "tmp", "outside"].map(|name| root.path().join(name));
	for dir in [&server, &tmp, &outside] {
		std::fs::create_dir(dir).expect("folder");
	}
	std::fs::write(outside.join("secret.txt"), "panel data").expect("secret");
	let exe = std::env::current_exe().expect("test binary");
	let [allowed, refused] = free_ports();
	let spec = SandboxSpec::for_server(ServerConfinement {
		launcher: exe.clone(),
		server_dir: &server,
		tmp_dir: &tmp,
		java: Some(&exe),
		bind_tcp: vec![allowed],
	})
	.expect("spec");

	let status = Command::new(&spec.launcher)
		.args(spec.args(&exe))
		.arg(PROBE)
		.args([&server, &tmp, &outside])
		.args([allowed.to_string(), refused.to_string(), support.tcp_bind().to_string()])
		.status()
		.expect("start the sandbox");

	assert!(status.success(), "the probe found a broken rule: {status}");
	assert!(server.join("world").join("level.dat").is_file(), "writes inside the server folder must land");
	assert!(!outside.join("escape.txt").exists(), "writes outside the server folder must be refused");
	println!("test confinement ... ok (Landlock ABI {})", support.abi());
}

fn free_ports() -> [u16; 2] {
	let first = TcpListener::bind("127.0.0.1:0").expect("port");
	let second = TcpListener::bind("127.0.0.1:0").expect("port");
	[first.local_addr().unwrap().port(), second.local_addr().unwrap().port()]
}

fn probe(args: &[OsString]) -> i32 {
	let [server, tmp, outside, allowed, refused, check_bind] = args else {
		eprintln!("probe: expected six arguments");
		return 2;
	};
	let (server, tmp, outside) = (Path::new(server), Path::new(tmp), Path::new(outside));
	let mut failures = Vec::new();
	let mut expect = |name: &str, ok: bool| {
		if !ok {
			failures.push(name.to_owned());
		}
	};

	let world = server.join("world");
	expect("create a folder in the server folder", std::fs::create_dir(&world).is_ok());
	expect("write in the server folder", std::fs::write(world.join("level.dat_new"), "level").is_ok());
	expect("rename within the server folder", std::fs::rename(world.join("level.dat_new"), world.join("level.dat")).is_ok());
	expect("write in the temporary folder", std::fs::write(tmp.join("netty.so"), "lib").is_ok());
	expect("move from the temporary folder", std::fs::rename(tmp.join("netty.so"), server.join("netty.so")).is_ok());
	expect("write to /dev/null", std::fs::write("/dev/null", "x").is_ok());
	expect("read the system", std::fs::read_to_string("/etc/hostname").is_ok() || !Path::new("/etc/hostname").exists());
	expect("refuse a write outside", denied(std::fs::write(outside.join("escape.txt"), "x")));
	expect("refuse a read outside", denied(std::fs::read(outside.join("secret.txt"))));
	expect("refuse a move out of the folder", denied(std::fs::rename(world.join("level.dat"), outside.join("level.dat"))));
	expect("refuse a write to the system", denied(std::fs::write("/etc/obsidian-sandbox-probe", "x")));

	if check_bind == "true" {
		expect("listen on the server's port", TcpListener::bind(("127.0.0.1", port(allowed))).is_ok());
		expect("refuse another port", denied(TcpListener::bind(("127.0.0.1", port(refused)))));
		expect("take any free port", TcpListener::bind(("127.0.0.1", 0)).is_ok());
	}

	for failure in &failures {
		eprintln!("probe: could not {failure}");
	}
	i32::from(!failures.is_empty())
}

fn denied<T>(result: std::io::Result<T>) -> bool {
	matches!(result, Err(error) if error.kind() == ErrorKind::PermissionDenied)
}

fn port(value: &OsString) -> u16 {
	value.to_str().and_then(|value| value.parse().ok()).expect("port argument")
}
