use super::*;

fn find(list: &[PresetSuggestion], id: StartupPreset) -> &PresetSuggestion {
	list.iter().find(|suggestion| suggestion.id == id).unwrap()
}

#[test]
fn aikar_switches_region_size_above_twelve_gigabytes() {
	let small = suggestions(21, 4096);
	let large = suggestions(21, 16384);
	assert!(find(&small, StartupPreset::Aikar).args.contains("-XX:G1HeapRegionSize=8M"));
	assert!(find(&small, StartupPreset::Aikar).args.contains("-XX:InitiatingHeapOccupancyPercent=15"));
	assert!(find(&large, StartupPreset::Aikar).args.contains("-XX:G1HeapRegionSize=16M"));
	assert!(find(&large, StartupPreset::Aikar).args.contains("-XX:InitiatingHeapOccupancyPercent=20"));
}

#[test]
fn twelve_gigabytes_still_counts_as_small() {
	assert!(find(&suggestions(21, 12288), StartupPreset::Aikar).args.contains("-XX:G1HeapRegionSize=8M"));
}

#[test]
fn zgc_needs_java_21() {
	let old = suggestions(17, 4096);
	let zgc = find(&old, StartupPreset::GenerationalZgc);
	assert!(!zgc.available);
	assert!(zgc.unavailable_reason.as_deref().unwrap().contains("Java 17"));
	assert!(find(&suggestions(21, 4096), StartupPreset::GenerationalZgc).available);
}

#[test]
fn zgc_generational_flag_depends_on_java() {
	assert!(StartupPreset::GenerationalZgc.flags(21, 4096).contains(&"-XX:+ZGenerational".to_owned()));
	assert!(StartupPreset::GenerationalZgc.flags(22, 4096).contains(&"-XX:+ZGenerational".to_owned()));
	assert!(!StartupPreset::GenerationalZgc.flags(23, 4096).contains(&"-XX:+ZGenerational".to_owned()));
}

#[test]
fn recommendation_follows_heap_size() {
	assert!(find(&suggestions(21, 1024), StartupPreset::LowMemory).recommended);
	assert!(!find(&suggestions(21, 1024), StartupPreset::Aikar).recommended);
	assert!(find(&suggestions(8, 4096), StartupPreset::Aikar).recommended);
	assert_eq!(suggestions(8, 4096).iter().filter(|suggestion| suggestion.recommended).count(), 1);
}

#[test]
fn flags_never_set_the_heap_size() {
	for suggestion in suggestions(21, 4096) {
		assert!(!suggestion.args.contains("-Xm"), "{}", suggestion.args);
	}
}
