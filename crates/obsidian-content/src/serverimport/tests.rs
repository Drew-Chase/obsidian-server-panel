use std::io::{Cursor, Write};

use obsidian_loaders::import::{scripts_digest, sha256_hex};
use zip::write::SimpleFileOptions;

use super::{ScriptReport, is_bootstrapper, zip_report};
use crate::archive;

const INSTALL_SH: &[u8] = b"#!/bin/sh\ncurl -L https://example.test/ftb-server-installer -o installer\n";

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
	let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
	for (name, bytes) in entries {
		writer.start_file(*name, SimpleFileOptions::default()).unwrap();
		writer.write_all(bytes).unwrap();
	}
	writer.finish().unwrap().into_inner()
}

fn report(bytes: &[u8]) -> Option<ScriptReport> {
	zip_report(&mut archive::open(bytes).unwrap())
}

fn bootstrapper(bytes: &[u8]) -> bool {
	let mut zip = archive::open(bytes).unwrap();
	let report = zip_report(&mut zip);
	is_bootstrapper(&zip, report.as_ref())
}

#[test]
fn bootstrapper_reports_its_script_and_digest() {
	let bytes = zip(&[("install.sh", INSTALL_SH), ("README.md", b"read me")]);
	let report = report(&bytes).expect("a script report");
	assert_eq!(report.digest, scripts_digest([("install.sh", sha256_hex(INSTALL_SH).as_str())]));
	assert_eq!(report.scripts.len(), 1);
	assert_eq!(report.scripts[0].platform, "unix");
	assert_eq!(report.scripts[0].commands.len(), 1);
	assert_eq!(report.scripts[0].urls, ["https://example.test/ftb-server-installer"]);
	assert!(bootstrapper(&bytes));
}

#[test]
fn zips_with_an_installed_server_are_not_bootstrappers() {
	let bytes = zip(&[("install.sh", INSTALL_SH), ("server.jar", b"jar")]);
	assert!(report(&bytes).is_some());
	assert!(!bootstrapper(&bytes));
}

#[test]
fn zips_without_scripts_have_no_report() {
	let bytes = zip(&[("mods/a.jar", b"jar")]);
	assert!(report(&bytes).is_none());
	assert!(!bootstrapper(&bytes));
}

#[test]
fn extract_all_keeps_safe_entries_and_skips_escapes() {
	let dir = tempfile::tempdir().unwrap();
	let target = dir.path().join("instance");
	std::fs::create_dir_all(&target).unwrap();
	let bytes = zip(&[("install.sh", INSTALL_SH), ("nested/readme.txt", b"hi"), ("../escape.txt", b"no")]);
	archive::extract_all(Cursor::new(bytes), &target, None).unwrap();
	assert!(target.join("install.sh").is_file());
	assert!(target.join("nested/readme.txt").is_file());
	assert!(!dir.path().join("escape.txt").exists());
}
