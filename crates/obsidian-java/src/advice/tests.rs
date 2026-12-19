use super::*;

fn plan(max_mb: u32) -> MemoryPlan {
	MemoryPlan { max_mb, host_total_mb: 16384, host_usable_mb: 15360, others_mb: 0, others_count: 0 }
}

fn codes(plan: MemoryPlan) -> Vec<&'static str> {
	assess(plan).iter().map(|advice| advice.code).collect()
}

#[test]
fn a_comfortable_heap_has_no_advice() {
	assert!(assess(plan(4096)).is_empty());
}

#[test]
fn more_than_the_host_has_is_an_error() {
	let advice = assess(plan(20480));
	assert_eq!(advice.len(), 1);
	assert_eq!(advice[0].severity, AdviceSeverity::Error);
	assert!(advice[0].message.contains("20 GB"));
	assert!(advice[0].message.contains("16 GB"));
}

#[test]
fn eating_the_os_reserve_is_a_warning() {
	let advice = assess(plan(15872));
	assert_eq!(advice[0].code, "exceeds_usable");
	assert_eq!(advice[0].severity, AdviceSeverity::Warning);
	assert!(advice[0].message.contains("less than 1 GB"));
}

#[test]
fn other_servers_count_against_the_host() {
	let mut shared = plan(8192);
	shared.others_mb = 8192;
	shared.others_count = 2;
	let advice = assess(shared);
	assert_eq!(advice[0].code, "exceeds_with_others");
	assert!(advice[0].message.contains("2 other servers"));
	shared.others_count = 1;
	assert!(assess(shared)[0].message.contains("1 other server "));
}

#[test]
fn others_that_fit_are_silent() {
	let mut shared = plan(4096);
	shared.others_mb = 4096;
	shared.others_count = 1;
	assert!(assess(shared).is_empty());
}

#[test]
fn tiny_and_huge_heaps_get_a_note() {
	assert_eq!(codes(plan(512)), ["tiny_heap"]);
	let mut big = plan(40960);
	big.host_total_mb = 65536;
	big.host_usable_mb = 64512;
	assert_eq!(codes(big), ["large_heap"]);
}

#[test]
fn an_unknown_host_size_is_not_judged() {
	let mut unknown = plan(4096);
	unknown.host_total_mb = 0;
	unknown.host_usable_mb = 0;
	assert!(assess(unknown).is_empty());
}

#[test]
fn gigabytes_are_shown_with_one_decimal() {
	assert_eq!(gb(1536), "1.5 GB");
	assert_eq!(gb(512), "512 MB");
	assert_eq!(gb(2048), "2 GB");
}
