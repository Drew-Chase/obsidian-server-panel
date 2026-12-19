//! Restores that can fail or be interrupted. The current files are snapshotted first and a journal names that snapshot, so a
//! failed restore puts them back and one that was cut off is finished at the next boot.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use obsidian_common::{CommonError, Result, TaskHandle, ensure_room};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::chunks::ChunkStore;
use crate::manifest::{self, Manifest};
use crate::model::SnapshotInfo;
use crate::{locked, restore, snapshot};

pub(crate) const SAFETY_LABEL: &str = "before restore";
const JOURNAL: &str = "restore.json";

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
	snapshot: String,
	safety: String,
	subpath: Option<String>,
}

pub(crate) struct Files<'a> {
	pub dir: &'a Path,
	pub snapshots: &'a Path,
	pub chunks: &'a ChunkStore,
	pub target: &'a Path,
}

impl Files<'_> {
	/// Returns the snapshot of the replaced files next to the outcome, because it exists even when the restore fails.
	pub fn restore(
		&self,
		id: &str,
		subpath: Option<String>,
		safety_id: String,
		task: &TaskHandle,
	) -> Result<(SnapshotInfo, Result<()>)> {
		let wanted = manifest::read(self.snapshots, id)?;
		restore::ensure_contains(&wanted, subpath.as_deref())?;
		fs::create_dir_all(self.target)?;
		ensure_room(self.target, restore::space_needed(&wanted, self.target, subpath.as_deref()), "this restore")?;
		task.progress(0.0, "Saving the current files first");
		// The restore leaves whatever `wanted` excludes alone, so that is also all the safety snapshot may leave out.
		let safety = snapshot::build(self.target, self.chunks, wanted.excludes.clone(), safety_id, SAFETY_LABEL, task)?;
		manifest::write(self.snapshots, &safety)?;
		self.write_journal(&Journal { snapshot: id.to_owned(), safety: safety.id.clone(), subpath: subpath.clone() })?;
		let outcome = self.apply(&wanted, &safety, subpath.as_deref(), task);
		Ok((safety.info(), outcome))
	}

	pub fn resume(&self, task: &TaskHandle) -> Result<()> {
		let journal: Journal = serde_json::from_slice(&fs::read(self.journal())?)?;
		let safety = manifest::read(self.snapshots, &journal.safety)?;
		match manifest::read(self.snapshots, &journal.snapshot) {
			Ok(wanted) => self.apply(&wanted, &safety, journal.subpath.as_deref(), task),
			Err(error) => self.put_back(&safety, error, task),
		}
	}

	fn apply(&self, wanted: &Manifest, safety: &Manifest, subpath: Option<&str>, task: &TaskHandle) -> Result<()> {
		match restore::restore(wanted, self.chunks, self.target, subpath, task) {
			Ok(()) => self.clear_journal(),
			Err(error) => self.put_back(safety, error, task),
		}
	}

	fn put_back(&self, safety: &Manifest, cause: CommonError, task: &TaskHandle) -> Result<()> {
		task.progress(0.0, "The restore failed, putting the previous files back");
		restore::restore(safety, self.chunks, self.target, None, task).map_err(|error| {
			CommonError::Other(format!(
				"the restore failed ({cause}) and the previous files could not be put back ({error}); they are kept in snapshot {}",
				safety.id
			))
		})?;
		self.clear_journal()?;
		Err(CommonError::Other(format!("the restore failed and the previous files were put back: {cause}")))
	}

	fn write_journal(&self, journal: &Journal) -> Result<()> {
		let mut temp = NamedTempFile::new_in(self.dir)?;
		temp.write_all(&serde_json::to_vec(journal)?)?;
		temp.as_file().sync_all()?;
		Ok(locked::persist(temp, &self.journal())?)
	}

	fn clear_journal(&self) -> Result<()> {
		match locked::retry(|| fs::remove_file(self.journal())) {
			Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
			_ => Ok(()),
		}
	}

	fn journal(&self) -> PathBuf {
		self.dir.join(JOURNAL)
	}
}

pub(crate) fn is_interrupted(dir: &Path) -> bool {
	dir.join(JOURNAL).is_file()
}

#[cfg(test)]
mod tests {
	use obsidian_common::{EventBus, TaskRegistry};

	use super::*;

	struct Fixture {
		root: tempfile::TempDir,
		task: TaskHandle,
	}

	impl Fixture {
		fn new() -> Self {
			let root = tempfile::tempdir().unwrap();
			fs::create_dir_all(root.path().join("server/world")).unwrap();
			Self { root, task: TaskRegistry::new(EventBus::new()).create("test", "test", None) }
		}

		fn with<T>(&self, run: impl FnOnce(&Files<'_>) -> T) -> T {
			let dir = self.root.path().join("repo");
			let (snapshots, target) = (dir.join("snapshots"), self.root.path().join("server"));
			let chunks = ChunkStore::new(dir.join("chunks"));
			run(&Files { dir: &dir, snapshots: &snapshots, chunks: &chunks, target: &target })
		}

		fn put(&self, name: &str, text: &str) {
			fs::write(self.root.path().join("server").join(name), text).unwrap();
		}

		fn read(&self, name: &str) -> Option<String> {
			fs::read_to_string(self.root.path().join("server").join(name)).ok()
		}

		fn snapshot(&self, id: &str) -> Manifest {
			self.with(|files| {
				let built = snapshot::build(files.target, files.chunks, Vec::new(), id.into(), "manual", &self.task).unwrap();
				manifest::write(files.snapshots, &built).unwrap();
				built
			})
		}

		fn break_file(&self, manifest: &Manifest, path: &str) {
			let hash = &manifest.entries.iter().find(|entry| entry.path == path).unwrap().chunks[0];
			fs::write(self.root.path().join("repo/chunks").join(&hash[..2]).join(hash), b"broken").unwrap();
		}
	}

	#[test]
	fn a_restore_keeps_the_replaced_files_in_a_snapshot() {
		let fixture = Fixture::new();
		fixture.put("a.txt", "old");
		fixture.snapshot("old");
		fixture.put("a.txt", "new");
		let (safety, outcome) = fixture.with(|files| files.restore("old", None, "safety".into(), &fixture.task)).unwrap();
		outcome.unwrap();
		assert_eq!(safety.label, SAFETY_LABEL);
		assert_eq!(fixture.read("a.txt").as_deref(), Some("old"));
		assert!(!fixture.with(|files| is_interrupted(files.dir)));
		fixture.with(|files| files.restore("safety", None, "again".into(), &fixture.task)).unwrap().1.unwrap();
		assert_eq!(fixture.read("a.txt").as_deref(), Some("new"));
	}

	#[test]
	fn a_failed_restore_puts_the_previous_files_back() {
		let fixture = Fixture::new();
		fixture.put("a.txt", "old a");
		fixture.put("b.txt", "old b");
		let old = fixture.snapshot("old");
		fixture.put("a.txt", "new a");
		fixture.put("b.txt", "new b");
		fixture.put("world/new.dat", "added since");
		fixture.break_file(&old, "b.txt");
		let outcome = fixture.with(|files| files.restore("old", None, "safety".into(), &fixture.task)).unwrap().1;
		assert!(outcome.unwrap_err().to_string().contains("previous files were put back"));
		assert_eq!(fixture.read("a.txt").as_deref(), Some("new a"));
		assert_eq!(fixture.read("b.txt").as_deref(), Some("new b"));
		assert_eq!(fixture.read("world/new.dat").as_deref(), Some("added since"));
		assert!(!fixture.with(|files| is_interrupted(files.dir)));
	}

	#[test]
	fn an_interrupted_restore_is_finished() {
		let fixture = Fixture::new();
		fixture.put("a.txt", "old a");
		fixture.put("b.txt", "old b");
		fixture.snapshot("old");
		fixture.put("a.txt", "new a");
		fixture.put("b.txt", "new b");
		fixture.snapshot("safety");
		fixture.with(|files| {
			files.write_journal(&Journal { snapshot: "old".into(), safety: "safety".into(), subpath: None }).unwrap();
			fixture.put("a.txt", "old a");
			assert!(is_interrupted(files.dir));
			files.resume(&fixture.task).unwrap();
			assert!(!is_interrupted(files.dir));
		});
		assert_eq!(fixture.read("b.txt").as_deref(), Some("old b"));
	}
}
