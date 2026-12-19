mod advice;
mod detect;
mod manager;
mod piston;
mod presets;
mod probe;
mod runtime;
mod temurin;

pub use advice::{AdviceSeverity, MemoryAdvice, MemoryPlan, assess as assess_memory};
pub use manager::JavaManager;
pub use presets::{PresetSuggestion, StartupPreset, suggestions as startup_presets};
pub use runtime::{AvailableJava, JavaRequirement, JavaRuntime, JavaSource, component_for_major, major_of_version};

pub const COMPONENTS: [&str; 7] = [
	"java-runtime-alpha",
	"java-runtime-beta",
	"java-runtime-gamma",
	"java-runtime-delta",
	"java-runtime-gamma-snapshot",
	"java-runtime-epsilon",
	"jre-legacy",
];

pub fn is_component(name: &str) -> bool {
	COMPONENTS.contains(&name)
}
