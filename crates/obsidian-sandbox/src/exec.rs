use crate::SandboxArgs;

#[derive(Debug, thiserror::Error)]
pub enum SandboxError {
	#[error("server isolation is only available on Linux")]
	Unsupported,
	#[cfg(target_os = "linux")]
	#[error("could not confine the server")]
	Landlock(#[from] landlock::RulesetError),
	#[error("could not start {program}")]
	Start { program: String, source: std::io::Error },
}

/// Confines this process, then replaces it with the command, which keeps the confinement. Returns only on failure.
/// Call it before anything starts a thread, so no thread of this process is left unconfined.
pub fn exec(args: SandboxArgs) -> SandboxError {
	platform::exec(args)
}

#[cfg(target_os = "linux")]
mod platform {
	use std::os::unix::process::CommandExt;

	use landlock::{
		ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, NetPort, RestrictionStatus, Ruleset, RulesetAttr,
		RulesetCreatedAttr, RulesetError, RulesetStatus, Scope, path_beneath_rules,
	};

	use super::SandboxError;
	use crate::SandboxArgs;

	const NEWEST: ABI = ABI::V10;

	pub fn exec(args: SandboxArgs) -> SandboxError {
		let status = match restrict(&args) {
			Ok(status) => status,
			Err(error) => return error.into(),
		};
		if status.ruleset == RulesetStatus::NotEnforced {
			eprintln!("Obsidian: this kernel cannot isolate the server (Landlock is missing, turned off or older than Linux 5.19), so it runs unconfined");
		}
		let Some((program, rest)) = args.command.split_first() else {
			return SandboxError::Start { program: String::new(), source: std::io::ErrorKind::InvalidInput.into() };
		};
		let source = std::process::Command::new(program).args(rest).exec();
		SandboxError::Start { program: program.to_string_lossy().into_owned(), source }
	}

	/// Binding port 0 asks the kernel for any free port. Netty does that to learn whether IPv6 works, and when it is
	/// refused it opens IPv4 sockets and gives them the IPv6 wildcard, so a server cannot listen at all.
	const ANY_FREE_PORT: u16 = 0;

	/// Linux 5.13's first Landlock ABI refuses every rename between folders, which would break world saves and plugin
	/// updates, so on that kernel the whole ruleset is skipped instead.
	fn restrict(args: &SandboxArgs) -> Result<RestrictionStatus, RulesetError> {
		let ports = args.bind_tcp.iter().copied().chain([ANY_FREE_PORT]);
		Ruleset::default()
			.set_compatibility(CompatLevel::SoftRequirement)
			.handle_access(AccessFs::Refer)?
			.set_compatibility(CompatLevel::BestEffort)
			.handle_access(AccessFs::from_all(NEWEST))?
			.handle_access(AccessNet::BindTcp)?
			.scope(Scope::from_all(NEWEST))?
			.create()?
			.add_rules(path_beneath_rules(&args.read_write, AccessFs::from_all(NEWEST)))?
			.add_rules(path_beneath_rules(&args.read_only, AccessFs::from_read(NEWEST)))?
			.add_rules(ports.map(|port| Ok::<_, RulesetError>(NetPort::new(port, AccessNet::BindTcp))))?
			.restrict_self()
	}
}

#[cfg(not(target_os = "linux"))]
mod platform {
	use super::SandboxError;
	use crate::SandboxArgs;

	pub fn exec(_args: SandboxArgs) -> SandboxError {
		SandboxError::Unsupported
	}
}
