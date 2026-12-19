use std::sync::OnceLock;

/// What the running kernel's Landlock can enforce. The kernel does not change while the panel runs, so it is probed once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
	abi: u32,
}

impl Support {
	pub fn current() -> Self {
		static CURRENT: OnceLock<Support> = OnceLock::new();
		*CURRENT.get_or_init(|| Self { abi: kernel_abi() })
	}

	pub const fn from_abi(abi: u32) -> Self {
		Self { abi }
	}

	/// The Landlock ABI version, or 0 when the kernel has none or it is turned off.
	pub fn abi(self) -> u32 {
		self.abi
	}

	/// ABI 1 refuses every rename between folders, which servers do all the time, so it is treated as no support.
	pub fn filesystem(self) -> bool {
		self.abi >= 2
	}

	pub fn tcp_bind(self) -> bool {
		self.abi >= 4
	}

	pub fn signals(self) -> bool {
		self.abi >= 6
	}

	/// Pathname UNIX sockets, such as the runner sockets of other servers.
	pub fn unix_sockets(self) -> bool {
		self.abi >= 9
	}
}

#[cfg(target_os = "linux")]
fn kernel_abi() -> u32 {
	const LANDLOCK_CREATE_RULESET_VERSION: libc::c_uint = 1;
	// SAFETY: with a null attribute, a zero size and only the version flag, the call reads no memory and returns the
	// ABI version, or -1 when Landlock is missing or off.
	let version =
		unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<libc::c_void>(), 0usize, LANDLOCK_CREATE_RULESET_VERSION) };
	u32::try_from(version).unwrap_or(0)
}

#[cfg(not(target_os = "linux"))]
fn kernel_abi() -> u32 {
	0
}

#[cfg(test)]
mod tests {
	use super::Support;

	#[test]
	fn each_protection_needs_its_kernel() {
		let abi1 = Support::from_abi(1);
		assert!(!abi1.filesystem());
		let abi3 = Support::from_abi(3);
		assert!(abi3.filesystem() && !abi3.tcp_bind());
		let abi6 = Support::from_abi(6);
		assert!(abi6.tcp_bind() && abi6.signals() && !abi6.unix_sockets());
		assert!(Support::from_abi(10).unix_sockets());
	}
}
