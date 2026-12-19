use serde::Serialize;
use utoipa::ToSchema;

const LARGE_HEAP_MB: u32 = 12 * 1024;
const SMALL_HEAP_MB: u32 = 1024;
const ZGC_GENERATIONAL_FIRST: u8 = 21;
const ZGC_GENERATIONAL_DEFAULT: u8 = 23;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StartupPreset {
	Aikar,
	GenerationalZgc,
	LowMemory,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct PresetSuggestion {
	pub id: StartupPreset,
	pub label: &'static str,
	pub description: &'static str,
	pub args: String,
	pub available: bool,
	pub unavailable_reason: Option<String>,
	pub recommended: bool,
	pub pin_memory: bool,
}

impl StartupPreset {
	const ALL: [Self; 3] = [Self::Aikar, Self::GenerationalZgc, Self::LowMemory];

	fn label(self) -> &'static str {
		match self {
			Self::Aikar => "Aikar's flags",
			Self::GenerationalZgc => "Generational ZGC",
			Self::LowMemory => "Low memory",
		}
	}

	fn description(self) -> &'static str {
		match self {
			Self::Aikar => "G1 tuned for Minecraft's allocation pattern. The usual choice on every Java version.",
			Self::GenerationalZgc => "Pauses of a millisecond or two on large heaps, at the cost of extra memory and CPU.",
			Self::LowMemory => "Serial collector with the smallest footprint, for heaps of 1 GB or less and single-core hosts.",
		}
	}

	fn pin_memory(self) -> bool {
		!matches!(self, Self::LowMemory)
	}

	fn unavailable_reason(self, java_major: u8) -> Option<String> {
		match self {
			Self::GenerationalZgc if java_major < ZGC_GENERATIONAL_FIRST => {
				Some(format!("Needs Java {ZGC_GENERATIONAL_FIRST} or newer; this server uses Java {java_major}."))
			}
			_ => None,
		}
	}

	pub fn flags(self, java_major: u8, heap_mb: u32) -> Vec<String> {
		match self {
			Self::Aikar => aikar_flags(heap_mb),
			Self::GenerationalZgc => zgc_flags(java_major),
			Self::LowMemory => owned(["-XX:+UseSerialGC", "-XX:+DisableExplicitGC", "-XX:+PerfDisableSharedMem"]),
		}
	}
}

fn owned<const N: usize>(flags: [&str; N]) -> Vec<String> {
	flags.into_iter().map(str::to_owned).collect()
}

fn aikar_flags(heap_mb: u32) -> Vec<String> {
	let (new_size, max_new_size, region, reserve, occupancy) =
		if heap_mb > LARGE_HEAP_MB { (40, 50, 16, 15, 20) } else { (30, 40, 8, 20, 15) };
	let mut flags = owned([
		"-XX:+UseG1GC",
		"-XX:+ParallelRefProcEnabled",
		"-XX:MaxGCPauseMillis=200",
		"-XX:+UnlockExperimentalVMOptions",
		"-XX:+DisableExplicitGC",
		"-XX:+AlwaysPreTouch",
	]);
	flags.extend([
		format!("-XX:G1NewSizePercent={new_size}"),
		format!("-XX:G1MaxNewSizePercent={max_new_size}"),
		format!("-XX:G1HeapRegionSize={region}M"),
		format!("-XX:G1ReservePercent={reserve}"),
		"-XX:G1HeapWastePercent=5".to_owned(),
		"-XX:G1MixedGCCountTarget=4".to_owned(),
		format!("-XX:InitiatingHeapOccupancyPercent={occupancy}"),
	]);
	flags.extend(owned([
		"-XX:G1MixedGCLiveThresholdPercent=90",
		"-XX:G1RSetUpdatingPauseTimePercent=5",
		"-XX:SurvivorRatio=32",
		"-XX:+PerfDisableSharedMem",
		"-XX:MaxTenuringThreshold=1",
		"-Dusing.aikars.flags=https://mcflags.emc.gs",
		"-Daikars.new.flags=true",
	]));
	flags
}

fn zgc_flags(java_major: u8) -> Vec<String> {
	let mut flags = owned(["-XX:+UseZGC"]);
	if java_major < ZGC_GENERATIONAL_DEFAULT {
		flags.push("-XX:+ZGenerational".to_owned());
	}
	flags.extend(owned(["-XX:+AlwaysPreTouch", "-XX:+DisableExplicitGC", "-XX:+PerfDisableSharedMem"]));
	flags
}

pub fn suggestions(java_major: u8, heap_mb: u32) -> Vec<PresetSuggestion> {
	let recommended = if heap_mb <= SMALL_HEAP_MB { StartupPreset::LowMemory } else { StartupPreset::Aikar };
	StartupPreset::ALL
		.into_iter()
		.map(|preset| {
			let unavailable_reason = preset.unavailable_reason(java_major);
			PresetSuggestion {
				id: preset,
				label: preset.label(),
				description: preset.description(),
				args: preset.flags(java_major, heap_mb).join(" "),
				available: unavailable_reason.is_none(),
				unavailable_reason,
				recommended: preset == recommended,
				pin_memory: preset.pin_memory(),
			}
		})
		.collect()
}

#[cfg(test)]
mod tests;
