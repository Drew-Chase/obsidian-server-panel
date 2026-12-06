use super::{File, listing_versions, server_file_index, version_token};

const MAIN: &str = r#"{"id":100,"modId":1,"displayName":"FTB Evolution 2 1.12.0","fileName":"ftb-evolution-2-1.12.0.zip","fileDate":"2026-12-01T10:00:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[]}"#;
const LINKED_SERVER: &str = r#"{"id":200,"modId":1,"displayName":"FTB Evolution 2 1.12.0 Server","fileName":"ftb-evolution-2-1.12.0-server.zip","fileDate":"2026-12-02T16:41:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[],"parentProjectFileId":100,"isServerPack":false}"#;
const CLIENT_EXTRA: &str = r#"{"id":300,"modId":1,"displayName":"Client extras 1.12.0","fileName":"ftb-evolution-2-1.12.0-client-extras.zip","fileDate":"2026-12-02T12:00:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[],"parentProjectFileId":100}"#;
const OTHER_BUILD_SERVER: &str = r#"{"id":400,"modId":1,"displayName":"FTB Evolution 2 1.11.0 Server","fileName":"ftb-evolution-2-1.11.0-server.zip","fileDate":"2026-12-03T16:41:00Z","gameVersions":["1.21.1","NeoForge"],"hashes":[]}"#;
const NAME_ONLY_SERVER: &str = r#"{"id":500,"modId":1,"displayName":"FTB Evolution 2 1.12.0 Server","fileName":"ftb-evolution-2-1.12.0-server.zip","fileDate":"2026-12-04T16:41:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[]}"#;
const FLAGGED_SERVER: &str = r#"{"id":600,"modId":1,"displayName":"Dedicated files","fileName":"dedicated.zip","fileDate":"2026-12-01T09:00:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[],"isServerPack":true}"#;

fn files(entries: &[&str]) -> Vec<File> {
	entries
		.iter()
		.map(|json| serde_json::from_str(json).expect("CurseForge file JSON"))
		.collect()
}

#[test]
fn linked_server_zip_beats_a_name_only_match() {
	let listing = files(&[MAIN, CLIENT_EXTRA, LINKED_SERVER, NAME_ONLY_SERVER, OTHER_BUILD_SERVER]);
	let index = server_file_index(&listing[0], &listing).expect("a server file");
	assert_eq!(listing[index].id, 200);
}

#[test]
fn explicit_server_flag_wins_for_the_same_build() {
	let listing = files(&[MAIN, LINKED_SERVER, FLAGGED_SERVER]);
	let index = server_file_index(&listing[0], &listing).expect("a server file");
	assert_eq!(listing[index].id, 600);
}

#[test]
fn no_server_candidate_returns_none() {
	let listing = files(&[MAIN, CLIENT_EXTRA, OTHER_BUILD_SERVER]);
	assert!(server_file_index(&listing[0], &listing).is_none());
}

#[test]
fn modpack_listing_hides_server_files_and_flags_the_main_file() {
	let versions = listing_versions(files(&[MAIN, CLIENT_EXTRA, LINKED_SERVER, NAME_ONLY_SERVER, OTHER_BUILD_SERVER]), true);
	let ids: Vec<&str> = versions.iter().map(|version| version.id.as_str()).collect();
	assert_eq!(ids, ["100", "300", "400"]);
	assert!(versions[0].has_server_pack);
	assert!(!versions[1].has_server_pack);
}

#[test]
fn version_token_needs_a_dotted_version() {
	assert_eq!(version_token("FTB Evolution 2 1.12.0 Server"), Some("1.12.0"));
	assert_eq!(version_token("Evolution 2"), None);
}
