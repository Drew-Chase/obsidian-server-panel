use obsidian_common::{CommonError, Result};

pub(crate) const DEFAULT_LEVEL_NAME: &str = "world";
pub(crate) const LEVEL_NAME_KEY: &str = "level-name";
pub(crate) const LEVEL_SEED_KEY: &str = "level-seed";
/// Bukkit-based servers keep the Nether and the End in folders beside the world, named after it.
pub(crate) const COMPANION_SUFFIXES: [&str; 2] = ["_nether", "_the_end"];
/// Folders the panel itself writes while it changes worlds. They are never listed as worlds.
pub(crate) const WORK_PREFIX: &str = ".obsidian-world-";
const MAX_NAME_LEN: usize = 64;
const MAX_SEED_LEN: usize = 128;
const SERVER_FOLDERS: [&str; 15] = [
	"mods",
	"plugins",
	"config",
	"defaultconfigs",
	"libraries",
	"versions",
	"logs",
	"crash-reports",
	"cache",
	"resourcepacks",
	"datapacks",
	"kubejs",
	"scripts",
	"obsidian-map",
	".fabric",
];
const WINDOWS_DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// Every folder a world named `name` may use.
pub(crate) fn folder_names(name: &str) -> [String; 3] {
	[name.to_owned(), format!("{name}{}", COMPANION_SUFFIXES[0]), format!("{name}{}", COMPANION_SUFFIXES[1])]
}

pub(crate) fn companion_base(name: &str) -> Option<&str> {
	COMPANION_SUFFIXES.iter().find_map(|suffix| name.strip_suffix(suffix)).filter(|base| !base.is_empty())
}

/// A name for a folder the panel creates. Existing worlds keep whatever name they have.
pub fn validate_name(name: &str) -> Result<()> {
	let lower = name.to_ascii_lowercase();
	let problem = if name.is_empty() || name.len() > MAX_NAME_LEN {
		Some(format!("a world name has 1 to {MAX_NAME_LEN} characters"))
	} else if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_' | '.')) {
		Some("a world name may only use letters, digits, spaces, dots, dashes and underscores".to_owned())
	} else if name.starts_with(['.', ' ']) || name.ends_with(['.', ' ']) {
		Some("a world name cannot start or end with a dot or a space".to_owned())
	} else if companion_base(name).is_some() {
		Some("a world name cannot end in _nether or _the_end".to_owned())
	} else if SERVER_FOLDERS.contains(&lower.as_str()) || is_windows_device(&lower) {
		Some(format!("`{name}` is reserved for the server"))
	} else {
		None
	};
	problem.map_or(Ok(()), |message| Err(CommonError::Invalid(message)))
}

fn is_windows_device(lower: &str) -> bool {
	let stem = lower.split('.').next().unwrap_or(lower);
	WINDOWS_DEVICES.contains(&stem)
		|| ["com", "lpt"]
			.iter()
			.any(|prefix| stem.strip_prefix(prefix).is_some_and(|digit| digit.len() == 1 && digit.as_bytes()[0].is_ascii_digit()))
}

pub fn normalize_seed(seed: &str) -> Result<String> {
	let seed = seed.trim();
	if seed.len() > MAX_SEED_LEN {
		return Err(CommonError::Invalid(format!("a seed has at most {MAX_SEED_LEN} characters")));
	}
	if seed.chars().any(char::is_control) {
		return Err(CommonError::Invalid("a seed cannot contain control characters".into()));
	}
	Ok(seed.to_owned())
}

pub(crate) fn level_name(properties: &std::collections::BTreeMap<String, String>) -> String {
	properties
		.get(LEVEL_NAME_KEY)
		.map(|name| name.trim())
		.filter(|name| !name.is_empty())
		.unwrap_or(DEFAULT_LEVEL_NAME)
		.to_owned()
}
