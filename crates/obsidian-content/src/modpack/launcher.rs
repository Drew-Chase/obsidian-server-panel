use std::collections::BTreeSet;
use std::io::{Read, Seek};

use obsidian_loaders::import::{OwnLauncher, is_start_script, own_launcher};
use zip::ZipArchive;

use crate::archive;

/// The launcher a complete server pack starts through instead of the mod loader's jar, read from its start script.
/// The script for this platform is read first.
pub(crate) fn of_zip<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Option<OwnLauncher> {
	let root = archive::wrapper(zip);
	let root_files: BTreeSet<String> = zip
		.file_names()
		.filter_map(|name| name.ok())
		.filter_map(|name| name.strip_prefix(root.as_str()).map(str::to_owned))
		.filter(|name| !name.is_empty() && !name.contains('/'))
		.collect();
	let native = if cfg!(windows) { ".bat" } else { ".sh" };
	let mut scripts: Vec<&String> = root_files.iter().filter(|name| is_start_script(name)).collect();
	scripts.sort_by_key(|name| !name.to_ascii_lowercase().ends_with(native));
	scripts.into_iter().find_map(|script| {
		let text = archive::read_text(zip, &format!("{root}{script}"))?;
		own_launcher(&text, &root_files, |name| archive::read_text(zip, &format!("{root}{name}")))
	})
}
