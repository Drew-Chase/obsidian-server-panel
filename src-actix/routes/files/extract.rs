use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use obsidian_common::unpack::{self, Limits, Unpacker};
use obsidian_common::{ByteProgress, CommonError, Result, TaskHandle};
use obsidian_sftp::jail;
use serde_json::json;
use zip::ZipArchive;

#[derive(Debug, Clone, Copy)]
pub enum ArchiveKind {
	Zip,
	TarGz,
}

impl ArchiveKind {
	pub fn detect(path: &str) -> Result<Self> {
		let lower = path.to_ascii_lowercase();
		if lower.ends_with(".zip") {
			Ok(Self::Zip)
		} else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
			Ok(Self::TarGz)
		} else {
			Err(CommonError::Invalid("unsupported archive format, expected .zip, .tar.gz or .tgz".into()))
		}
	}
}

pub struct ExtractJob {
	pub root: PathBuf,
	pub kind: ArchiveKind,
	pub archive: PathBuf,
	/// Instance-relative archive path, reported in the finished task.
	pub rel: String,
	/// Instance-relative destination folder.
	pub dest_rel: String,
}

pub fn spawn(task: TaskHandle, job: ExtractJob) {
	tokio::task::spawn_blocking(move || {
		task.allow_cancel(true);
		match run(&task, &job) {
			Ok(entries) => task.finish(json!({ "path": job.rel, "dest": job.dest_rel, "entries": entries })),
			Err(error) => task.fail(error),
		}
	});
}

fn run(task: &TaskHandle, job: &ExtractJob) -> Result<usize> {
	let dest = jail::resolve(&job.root, &job.dest_rel)?;
	let unpacker = Unpacker::new(&dest, Limits::default())?.reporting(ByteProgress::new(task, 0));
	let target = |name: &Path| jail::resolve(&job.root, Path::new(&job.dest_rel).join(name));
	match job.kind {
		ArchiveKind::Zip => extract_zip(&job.archive, target, unpacker),
		ArchiveKind::TarGz => unpack::unpack_tar_gz(&job.archive, target, unpacker),
	}
}

fn extract_zip(archive: &Path, target: impl Fn(&Path) -> Result<PathBuf>, unpacker: Unpacker<'_>) -> Result<usize> {
	let mut zip = ZipArchive::new(BufReader::new(File::open(archive)?))
		.map_err(|error| CommonError::Invalid(format!("not a valid zip archive: {error}")))?;
	let picks = unpack::zip_names(&mut zip)?
		.into_iter()
		.map(|entry| Ok((entry.index, target(&entry.name)?)))
		.collect::<Result<Vec<_>>>()?;
	unpack::unpack_zip(&mut zip, &picks, unpacker)
}

#[cfg(test)]
mod tests {
	use std::io::Write;

	use obsidian_common::{EventBus, TaskRegistry, TaskStatus};
	use zip::write::SimpleFileOptions;

	use super::*;

	fn job(root: &Path, archive: &str) -> ExtractJob {
		ExtractJob {
			root: root.to_path_buf(),
			kind: ArchiveKind::detect(archive).unwrap(),
			archive: root.join(archive),
			rel: archive.to_owned(),
			dest_rel: "out".to_owned(),
		}
	}

	#[test]
	fn extracts_a_zip_into_the_destination_with_full_progress() {
		let dir = tempfile::tempdir().unwrap();
		let mut writer = zip::ZipWriter::new(File::create(dir.path().join("pack.zip")).unwrap());
		writer.start_file("mods/a.jar", SimpleFileOptions::default()).unwrap();
		writer.write_all(&[7; 2048]).unwrap();
		writer.finish().unwrap();
		std::fs::create_dir(dir.path().join("out")).unwrap();
		let registry = TaskRegistry::new(EventBus::new());
		let task = registry.create("file_extract", "test", None);

		assert_eq!(run(&task, &job(dir.path(), "pack.zip")).unwrap(), 1);

		assert_eq!(std::fs::read(dir.path().join("out/mods/a.jar")).unwrap().len(), 2048);
		let record = registry.get(task.id()).unwrap();
		assert_eq!(record.progress, 1.0);
		assert_eq!(record.status, TaskStatus::Running);
	}

	#[test]
	fn a_cancelled_extraction_leaves_nothing_behind() {
		let dir = tempfile::tempdir().unwrap();
		let mut writer = zip::ZipWriter::new(File::create(dir.path().join("pack.zip")).unwrap());
		writer.start_file("world/region.mca", SimpleFileOptions::default()).unwrap();
		writer.write_all(&[1; 4096]).unwrap();
		writer.finish().unwrap();
		std::fs::create_dir(dir.path().join("out")).unwrap();
		let registry = TaskRegistry::new(EventBus::new());
		let task = registry.create("file_extract", "test", None);
		task.cancel();

		assert!(matches!(run(&task, &job(dir.path(), "pack.zip")), Err(CommonError::Cancelled)));

		assert_eq!(std::fs::read_dir(dir.path().join("out")).unwrap().count(), 0);
	}
}
