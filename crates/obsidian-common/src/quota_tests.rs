use std::sync::Mutex;

use super::*;
use crate::disk::{SpaceBudget, ensure_room};
use crate::unpack::{Limits, Unpacker};

const MIB: u64 = 1024 * 1024;

/// Quotas are process-wide, so the tests that set them take turns.
static TURN: Mutex<()> = Mutex::new(());

fn scope(label: &str, root: &Path, limit: u64, used: u64) -> QuotaScope {
	QuotaScope { label: label.into(), roots: vec![root.to_path_buf()], limit, used }
}

#[test]
fn writes_outside_every_quota_pass() {
	let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
	let dir = tempfile::tempdir().unwrap();
	replace(vec![scope("this panel", &dir.path().join("panel"), MIB, MIB)]);
	assert!(check(&dir.path().join("elsewhere/file"), u64::MAX, "a test").is_ok());
	replace(Vec::new());
}

#[test]
fn the_tightest_covering_quota_refuses() {
	let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
	let dir = tempfile::tempdir().unwrap();
	let server = dir.path().join("instances/1");
	replace(vec![scope("this panel", dir.path(), 100 * MIB, 10 * MIB), scope("the server Survival", &server, 20 * MIB, 15 * MIB)]);
	assert!(check(&server.join("world/region"), 5 * MIB, "this upload").is_ok());
	let error = check(&server.join("world/region"), 6 * MIB, "this upload").unwrap_err();
	assert!(matches!(&error, CommonError::InsufficientStorage(message) if message.contains("the server Survival")), "{error}");
	assert!(check(&dir.path().join("instances/2"), 80 * MIB, "this upload").is_ok());
	replace(Vec::new());
}

#[test]
fn claims_count_until_the_next_measurement() {
	let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
	let dir = tempfile::tempdir().unwrap();
	replace(vec![scope("this panel", dir.path(), 10 * MIB, 0)]);
	claim(&dir.path().join("a"), 6 * MIB, "the first upload").unwrap();
	assert!(claim(&dir.path().join("b"), 6 * MIB, "the second upload").is_err());
	assert_eq!(current()[0].used, 6 * MIB);
	replace(vec![scope("this panel", dir.path(), 10 * MIB, 0)]);
	assert!(claim(&dir.path().join("b"), 6 * MIB, "the second upload").is_ok());
	replace(Vec::new());
}

#[test]
fn free_space_checks_honour_quotas() {
	let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
	let dir = tempfile::tempdir().unwrap();
	replace(vec![scope("this panel", dir.path(), MIB, 0)]);
	assert!(matches!(ensure_room(dir.path(), 2 * MIB, "this install"), Err(CommonError::InsufficientStorage(_))));
	assert!(SpaceBudget::new(dir.path(), "this download").check(2 * MIB).is_err());
	let mut unpacker = Unpacker::new(dir.path(), Limits::default()).unwrap();
	assert!(unpacker.plan(1, 2 * MIB).is_err());
	replace(Vec::new());
}

#[test]
fn folders_are_measured() {
	let dir = tempfile::tempdir().unwrap();
	std::fs::create_dir(dir.path().join("world")).unwrap();
	std::fs::write(dir.path().join("world/level.dat"), [0u8; 100]).unwrap();
	std::fs::write(dir.path().join("server.properties"), [0u8; 20]).unwrap();
	assert_eq!(dir_size(dir.path()), 120);
	assert_eq!(dir_size(&dir.path().join("missing")), 0);
}
