use std::collections::BTreeSet;

const LOADER_JARS: [&str; 7] = ["forge-", "minecraftforge-", "neoforge-", "minecraft_server", "server", "fabric-server", "quilt-server"];
const USER_ARGS: &str = "user_jvm_args.txt";
const MODERN_FLAGS: [&str; 2] = ["--add-opens", "--add-modules"];
/// The Java a launcher gets when its arguments only exist since Java 9 and nothing names a version.
const MODERN_JAVA: u8 = 21;

/// How a complete server starts when its own script does not start the mod loader's jar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnLauncher {
	pub jar: String,
	pub args: Vec<String>,
	pub java_major: Option<u8>,
}

pub fn is_start_script(name: &str) -> bool {
	let lower = name.to_ascii_lowercase();
	!lower.contains('/')
		&& (lower.ends_with(".sh") || lower.ends_with(".bat") || lower.ends_with(".cmd"))
		&& !super::BOOTSTRAP_SCRIPTS.contains(&lower.as_str())
}

/// The launcher a start script names, when it is a jar of the pack beside the loader's own jar. `root_files` are the
/// files at the top of the server, and `file_text` returns an argument file's text.
pub fn own_launcher(script: &str, root_files: &BTreeSet<String>, mut file_text: impl FnMut(&str) -> Option<String>) -> Option<OwnLauncher> {
	let (files, jar) = java_line(script)?;
	let ships_loader = root_files.iter().any(|name| name.ends_with(".jar") && is_loader_jar(name));
	if !ships_loader || !root_files.contains(&jar) || is_loader_jar(&jar) {
		return None;
	}
	let files: Vec<String> = files.into_iter().filter(|name| root_files.contains(name) && name != USER_ARGS).collect();
	let modern = files
		.iter()
		.filter_map(|name| file_text(name))
		.any(|text| MODERN_FLAGS.iter().any(|flag| text.contains(flag)));
	let mut args: Vec<String> = files.iter().map(|name| format!("@{name}")).collect();
	args.extend(["-jar".to_owned(), jar.clone()]);
	Some(OwnLauncher { jar, args, java_major: modern.then_some(MODERN_JAVA) })
}

fn is_loader_jar(name: &str) -> bool {
	let lower = name.to_ascii_lowercase();
	LOADER_JARS.iter().any(|prefix| lower.starts_with(prefix))
}

fn java_line(script: &str) -> Option<(Vec<String>, String)> {
	script.lines().find_map(|line| {
		let tokens: Vec<&str> = line.split_whitespace().map(|token| token.trim_matches(['"', '\''])).collect();
		let at = tokens.iter().position(|token| *token == "-jar")?;
		let jar = tokens.get(at + 1).filter(|name| name.to_ascii_lowercase().ends_with(".jar"))?;
		let files = tokens[..at].iter().filter_map(|token| token.strip_prefix('@')).map(str::to_owned).collect();
		Some((files, (*jar).to_owned()))
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	const GTNH: &str = "#!/usr/bin/env bash\nwhile true\ndo\n   java -Xms6G -Xmx6G -Dfml.readTimeout=180 @java9args.txt -jar lwjgl3ify-forgePatches.jar nogui\ndone\n";

	fn files(names: &[&str]) -> BTreeSet<String> {
		names.iter().map(|name| (*name).to_owned()).collect()
	}

	#[test]
	fn a_pack_with_its_own_launcher_starts_through_it_on_a_modern_java() {
		let root = files(&["lwjgl3ify-forgePatches.jar", "forge-1.7.10-10.13.4.1614-1.7.10-universal.jar", "minecraft_server.1.7.10.jar", "java9args.txt"]);
		let launcher = own_launcher(GTNH, &root, |_| Some("--add-opens\njava.base/java.io=ALL-UNNAMED".into())).unwrap();
		assert_eq!(launcher.args, ["@java9args.txt", "-jar", "lwjgl3ify-forgePatches.jar"]);
		assert_eq!(launcher.java_major, Some(21));
	}

	#[test]
	fn a_script_that_starts_the_loader_changes_nothing() {
		let root = files(&["forge-1.12.2-14.23.5.2860.jar", "minecraft_server.1.12.2.jar"]);
		assert_eq!(own_launcher("java -Xmx4G -jar forge-1.12.2-14.23.5.2860.jar nogui", &root, |_| None), None);
		assert_eq!(own_launcher("java @user_jvm_args.txt @libraries/net/neoforged/neoforge/21.1.1/unix_args.txt \"$@\"", &root, |_| None), None);
	}

	#[test]
	fn a_downloader_without_the_server_is_not_a_launcher() {
		let root = files(&["serverstarter-2.4.0.jar", "server-setup-config.yaml"]);
		assert_eq!(own_launcher("java -jar serverstarter-2.4.0.jar", &root, |_| None), None);
		let missing = files(&["forge-1.12.2-14.23.5.2860.jar"]);
		assert_eq!(own_launcher("\"$JAVA\" -jar \"$LAUNCHER\"", &missing, |_| None), None);
		assert_eq!(own_launcher("java -jar elsewhere.jar", &missing, |_| None), None);
	}

	#[test]
	fn memory_files_and_install_scripts_are_left_out() {
		let root = files(&["launcher.jar", "forge-1.12.2.jar", "user_jvm_args.txt", "extra.txt"]);
		let launcher = own_launcher("java @user_jvm_args.txt @extra.txt @gone.txt -jar 'launcher.jar' nogui", &root, |_| Some("-Dfile.encoding=UTF-8".into())).unwrap();
		assert_eq!(launcher.args, ["@extra.txt", "-jar", "launcher.jar"]);
		assert_eq!(launcher.java_major, None);
		assert!(is_start_script("StartServer.sh") && is_start_script("run.bat"));
		assert!(!is_start_script("install.sh") && !is_start_script("scripts/run.sh") && !is_start_script("notes.txt"));
	}
}
