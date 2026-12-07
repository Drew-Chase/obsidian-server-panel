use super::{detect_launch, directory_digest, ids_from_name, ids_from_script, installed_scripts, scan_script, scripts_digest, sha256_hex};

const SH_SCRIPT: &str = r#"#!/bin/sh

pack_id="135"
version_id="100663"

base_url="https://github.com/FTBTeam/FTB-Server-Installer/releases/latest/download/ftb-server-"

if command -v curl >/dev/null 2>&1; then
    curl -L "$download_url" -o "$outname" || { echo "Failed to download file"; exit 1; }
elif command -v wget >/dev/null 2>&1; then
    wget "$download_url" -O "$outname" || { echo "Failed to download file"; exit 1; }
fi
"#;

const BAT_SCRIPT: &str = r#"@echo off
set "packId=135"
set "packVersion=100663"
set "downloadUrl=https://github.com/FTBTeam/FTB-Server-Installer/releases/latest/download/ftb-server-"
curl -L -o %fileName%.exe %completeUrl%
"#;

fn runtime() -> tokio::runtime::Runtime {
	tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

#[test]
fn shell_downloads_are_flagged_and_unpinned() {
	let scan = scan_script(SH_SCRIPT);
	assert_eq!(scan.commands.len(), 2);
	assert_eq!(
		scan.urls,
		["https://github.com/FTBTeam/FTB-Server-Installer/releases/latest/download/ftb-server-"]
	);
	assert!(scan.unpinned);
}

#[test]
fn batch_downloads_are_flagged() {
	let scan = scan_script(BAT_SCRIPT);
	assert_eq!(scan.commands, ["curl -L -o %fileName%.exe %completeUrl%"]);
	assert_eq!(scan.urls.len(), 1);
	assert!(scan.unpinned);
}

#[test]
fn other_fetch_tools_are_flagged() {
	let text = "certutil -urlcache -split -f https://example.test/a.exe a.exe\n\
		Invoke-WebRequest -Uri https://example.test/b -OutFile b.exe\n\
		bitsadmin /transfer job https://example.test/c c.exe\n\
		Start-BitsTransfer -Source https://example.test/d";
	let scan = scan_script(text);
	assert_eq!(scan.commands.len(), 4);
	assert_eq!(scan.urls.len(), 4);
	assert!(!scan.unpinned);
}

#[test]
fn comments_and_plain_lines_are_not_reported() {
	let scan = scan_script("# curl https://example.test/x\necho hello\n:: wget https://example.test/y\nREM certutil https://example.test/z");
	assert!(scan.commands.is_empty());
	assert!(scan.urls.is_empty());
}

#[test]
fn digest_ignores_order_and_follows_content() {
	let first = scripts_digest([("install.sh", "aa"), ("install.bat", "bb")]);
	let reordered = scripts_digest([("install.bat", "bb"), ("install.sh", "aa")]);
	let changed = scripts_digest([("install.sh", "cc"), ("install.bat", "bb")]);
	assert_eq!(first, reordered);
	assert_ne!(first, changed);
}

#[test]
fn ftb_ids_come_from_the_installer_name_or_the_script() {
	assert_eq!(ids_from_name("ftb-server-installer_135_100663.exe"), Some(("135".into(), "100663".into())));
	assert_eq!(ids_from_name("ftb-server-installer"), None);
	assert_eq!(ids_from_script(SH_SCRIPT), Some(("135".into(), "100663".into())));
	assert_eq!(ids_from_script(BAT_SCRIPT), Some(("135".into(), "100663".into())));
}

#[test]
fn directory_digest_follows_the_script_files() {
	let dir = tempfile::tempdir().unwrap();
	assert_eq!(directory_digest(dir.path()).unwrap(), None);
	std::fs::write(dir.path().join("install.sh"), "echo hi").unwrap();
	assert_eq!(installed_scripts(dir.path()), ["install.sh"]);
	let expected = scripts_digest([("install.sh", sha256_hex(b"echo hi").as_str())]);
	assert_eq!(directory_digest(dir.path()).unwrap(), Some(expected));
}

#[test]
fn launch_prefers_the_newest_neoforge_args_file() {
	let dir = tempfile::tempdir().unwrap();
	let args = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
	for version in ["21.1.99", "21.1.200"] {
		let folder = dir.path().join("libraries/net/neoforged/neoforge").join(version);
		std::fs::create_dir_all(&folder).unwrap();
		std::fs::write(folder.join(args), "").unwrap();
	}
	let spec = runtime().block_on(detect_launch(dir.path())).unwrap().unwrap();
	assert_eq!(spec.args, [format!("@libraries/net/neoforged/neoforge/21.1.200/{args}")]);
}

#[test]
fn launch_falls_back_to_a_server_jar() {
	let dir = tempfile::tempdir().unwrap();
	std::fs::write(dir.path().join("server.jar"), b"jar").unwrap();
	let spec = runtime().block_on(detect_launch(dir.path())).unwrap().unwrap();
	assert_eq!(spec.args, ["-jar", "server.jar"]);
}

#[test]
fn ftb_installer_forces_install_over_the_bootstrap_files() {
	let installer = super::ftb::FtbInstaller {
		file: "ftb-server-installer_135_100663".to_owned(),
		pack: "135".to_owned(),
		version: "100663".to_owned(),
	};
	let args = super::ftb::args(&installer, std::path::Path::new("/srv/instance"));
	assert!(args.iter().any(|arg| arg == "-force"));
	assert!(args.windows(2).any(|pair| pair == ["-dir", "/srv/instance"]));
}
