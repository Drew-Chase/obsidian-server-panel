use super::{File, alternate_id, class_id, folder_of, listing_versions, server_file_index, usable_alternates, version_token};
use crate::platform::Kind;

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

const REAL_MAIN: &str = r#"{"id":9972545,"modId":1731757,"displayName":"FTB Evolution 2 1.12.0","fileName":"ftb-evolution-2-1.12.0.zip","fileDate":"2026-12-02T16:41:47.343Z","gameVersions":["NeoForge","26.1.2"],"hashes":[],"isServerPack":false,"serverPackFileId":null,"parentProjectFileId":null,"alternateFileId":9972548}"#;
const REAL_SERVER: &str = r#"{"id":9972548,"modId":1731757,"displayName":"FTB Evolution 2 1.12.0 Server files","fileName":"ftb-evolution-2-1.12.0-server.zip","fileDate":"2026-12-02T16:41:52.633Z","gameVersions":["NeoForge","26.1.2"],"hashes":[],"isServerPack":false,"serverPackFileId":null,"parentProjectFileId":9972545,"alternateFileId":0}"#;

#[test]
fn alternate_link_supplies_the_server_file_the_listing_hides() {
	let listing = files(&[REAL_MAIN]);
	let alternates = usable_alternates(&listing, files(&[REAL_SERVER]));
	let ids: Vec<u64> = alternates.iter().map(|file| file.id).collect();
	assert_eq!(ids, [9972548]);
}

#[test]
fn fetched_alternate_marks_the_main_file_and_stays_hidden() {
	let mut listing = files(&[REAL_MAIN]);
	let alternates = usable_alternates(&listing, files(&[REAL_SERVER]));
	listing.extend(alternates);
	let versions = listing_versions(listing, true);
	let ids: Vec<&str> = versions.iter().map(|version| version.id.as_str()).collect();
	assert_eq!(ids, ["9972545"]);
	assert!(versions[0].has_server_pack);
}

#[test]
fn zero_alternate_id_links_nothing() {
	let listing = files(&[REAL_SERVER]);
	assert_eq!(alternate_id(&listing[0]), None);
}

#[test]
fn alternate_that_is_not_a_server_file_is_ignored() {
	let main = files(&[r#"{"id":100,"modId":1,"displayName":"FTB Evolution 2 1.12.0","fileName":"ftb-evolution-2-1.12.0.zip","fileDate":"2026-12-01T10:00:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[],"alternateFileId":700}"#]);
	let alternate = files(&[r#"{"id":700,"modId":1,"displayName":"Client alternate 1.12.0","fileName":"ftb-evolution-2-1.12.0-alt.zip","fileDate":"2026-12-02T10:00:00Z","gameVersions":["26.1.2","NeoForge"],"hashes":[],"parentProjectFileId":100}"#]);
	assert!(usable_alternates(&main, alternate).is_empty());
}

#[test]
fn a_packs_zips_are_filed_by_project_type() {
	assert_eq!(folder_of(12), "resourcepacks");
	assert_eq!(folder_of(6552), "shaderpacks");
	assert_eq!(folder_of(class_id(Kind::Mod)), "mods");
}
