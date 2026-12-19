use serde::Serialize;
use utoipa::ToSchema;

const COMPRESSED_POINTER_LIMIT_MB: u32 = 32 * 1024;
const TINY_HEAP_MB: u32 = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AdviceSeverity {
	Info,
	Warning,
	Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub struct MemoryAdvice {
	pub severity: AdviceSeverity,
	pub code: &'static str,
	pub message: String,
}

#[derive(Debug, Clone, Copy)]
pub struct MemoryPlan {
	pub max_mb: u32,
	pub host_total_mb: u64,
	pub host_usable_mb: u64,
	pub others_mb: u64,
	pub others_count: usize,
}

fn gb(mb: u64) -> String {
	if mb >= 1024 {
		let tenths = mb * 10 / 1024;
		if tenths.is_multiple_of(10) { format!("{} GB", tenths / 10) } else { format!("{}.{} GB", tenths / 10, tenths % 10) }
	} else {
		format!("{mb} MB")
	}
}

fn advise(severity: AdviceSeverity, code: &'static str, message: String) -> MemoryAdvice {
	MemoryAdvice { severity, code, message }
}

pub fn assess(plan: MemoryPlan) -> Vec<MemoryAdvice> {
	let max = u64::from(plan.max_mb);
	let mut advice = Vec::new();
	if plan.host_total_mb > 0 && max > plan.host_total_mb {
		advice.push(advise(
			AdviceSeverity::Error,
			"exceeds_host",
			format!("The maximum of {} is more than the {} this host has. The server will be killed or swap heavily.", gb(max), gb(plan.host_total_mb)),
		));
	} else if plan.host_total_mb > 0 && max > plan.host_usable_mb {
		advice.push(advise(
			AdviceSeverity::Warning,
			"exceeds_usable",
			format!(
				"The maximum of {} leaves less than {} of the host's {} for the OS and the panel.",
				gb(max),
				gb(plan.host_total_mb - plan.host_usable_mb),
				gb(plan.host_total_mb),
			),
		));
	} else if plan.host_total_mb > 0 && plan.others_count > 0 && max + plan.others_mb > plan.host_usable_mb {
		advice.push(advise(
			AdviceSeverity::Warning,
			"exceeds_with_others",
			format!(
				"Together with {} other {} that run or start automatically ({}), this needs {} of the {} the host can spare.",
				plan.others_count,
				if plan.others_count == 1 { "server" } else { "servers" },
				gb(plan.others_mb),
				gb(max + plan.others_mb),
				gb(plan.host_usable_mb),
			),
		));
	}
	if plan.max_mb < TINY_HEAP_MB {
		advice.push(advise(
			AdviceSeverity::Info,
			"tiny_heap",
			"Less than 1 GB is only enough for a small vanilla server. Modded servers and large worlds need more.".to_owned(),
		));
	}
	if plan.max_mb > COMPRESSED_POINTER_LIMIT_MB {
		advice.push(advise(
			AdviceSeverity::Info,
			"large_heap",
			"Above 32 GB the JVM stops compressing object pointers, so a heap just over the limit holds less than one just under it.".to_owned(),
		));
	}
	advice
}

#[cfg(test)]
mod tests;
