//! Confines a Minecraft server to its own folder with Landlock before it starts. The runner launches the server as
//! `obsidian sandbox-exec --rw … --ro … --bind-tcp … -- <program>`, which applies the rules to itself and then
//! executes the program, so the server and every process it starts inherit them.

mod args;
mod exec;
mod spec;
mod support;

pub use args::SandboxArgs;
pub use exec::{SandboxError, exec};
pub use spec::{SUBCOMMAND, SandboxSpec, ServerConfinement};
pub use support::Support;
