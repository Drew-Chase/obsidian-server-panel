use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use obsidian_common::{CommonError, Result, TaskHandle, UserId};
use obsidian_instances::{CreateInstance, InstanceManager};
use serde_json::{Value, json};

use super::analyze::{EXCLUDED_FOLDERS, PACK_FILE};
use super::decisions;
use super::draft::{Draft, ExtraFile};
use super::model::{AnalyzedMod, ExportRequest, FolderChoice, FolderDecision, ModDecision};
use crate::archive;
use crate::http::{self, Checksums};
use crate::manager::{ContentManager, NewRecord};
use crate::manager::subdirectory;
use crate::modpack::{FileOrigin, InstallSource, InstallStep, PendingFile, Progress, ensure_trusted, failures};

impl ContentManager {
	pub fn start_export(
		&self,
		instances: Arc<InstanceManager>,
		owner: UserId,
		id: &str,
		request: ExportRequest,
	) -> Result<u64> {
		let draft = self.owned_draft(owner, id)?;
		let task = self
			.tasks
			.create("serverpack.export", format!("Exporting {}", draft.result.pack_name), Some(owner));
		let task_id = task.id();
		let manager = self.clone();
		let id = id.to_owned();
		tokio::spawn(async move {
			let work = async {
				let result = manager.run_export(&instances, owner, draft, request, &task).await?;
				manager.drafts.remove(&id);
				Ok(result)
			};
			manager.run_creation(&instances, &task, work).await;
		});
		Ok(task_id)
	}

	async fn run_export(
		&self,
		instances: &InstanceManager,
		owner: UserId,
		draft: Arc<Draft>,
		request: ExportRequest,
		task: &TaskHandle,
	) -> Result<Value> {
		task.progress(0.02, "Creating server");
		let include = include_decisions(&draft.result.mods, &request.mods);
		let folders = folder_decisions(&draft.result.folders, &request.folders);
		let name = match request.name.trim() {
			"" => draft.result.pack_name.clone(),
			name => name.to_owned(),
		};
		let (instance, mut tracked) = self
			.create_tracked(
				instances,
				CreateInstance {
					name,
					slug: None,
					accept_eula: request.accept_eula,
					loader: draft.result.loader,
					mc_version: draft.result.mc_version.clone(),
					loader_version: draft.loader_version.clone(),
					java_runtime_id: None,
					java_component: None,
					port: None,
					upnp_enabled: None,
					imported: false,
					defer_install: false,
				},
				owner,
				task,
				(draft.platform, &draft.project_id, &draft.version_id),
				Progress::new(InstallSource::Builder, InstallStep::Build),
			)
			.await?;
		let (instance_id, directory) = (instance.id, instance.directory);
		let mut warnings = Vec::new();
		let mut included = 0_usize;
		let mut missing = Vec::new();
		task.progress(0.2, "Copying mods");
		for (view, keep) in draft.result.mods.iter().zip(&include) {
			if !keep {
				continue;
			}
			match draft.mod_paths.get(view.index).and_then(Option::as_ref) {
				Some(path) => {
					self.copy_mod(instance_id, view, path, &draft.dir).await?;
					included += 1;
				}
				None => {
					warnings.push(format!("{} could not be downloaded, so it is listed as missing", view.filename));
					missing.push(missing_file(missing.len(), view));
				}
			}
		}
		task.progress(0.6, "Copying extra files");
		for extra in &draft.extras {
			let folder = extra.relative.split('/').next().unwrap_or_default();
			if !folders.get(folder).copied().unwrap_or(!EXCLUDED_FOLDERS.contains(&folder)) {
				continue;
			}
			if let Err(error) = self.fetch_extra(extra, &directory).await {
				warnings.push(format!("{} was not copied: {error}", extra.relative));
			}
		}
		task.progress(0.8, "Applying overrides");
		let pack_file = draft.dir.join(PACK_FILE);
		let prefixes = draft.overrides.clone();
		let target = directory.clone();
		let keep_folders = folders.clone();
		archive::on_task(task, 0.8, 0.95, move |progress| {
			archive::extract_prefixes_where(archive::file_reader(&pack_file)?, &prefixes, &target, Some(progress), |relative| {
				let folder = relative.split('/').next().unwrap_or_default();
				!relative.contains('/')
					|| keep_folders
						.get(folder)
						.copied()
						.unwrap_or(!EXCLUDED_FOLDERS.contains(&folder))
			})
		})
		.await?;
		for (view, keep) in draft.result.mods.iter().zip(&include) {
			if let Some(sha1) = view.sha1.as_deref() {
				let explicit = (*keep != view.auto_include()).then_some(*keep);
				decisions::save(self.db.pool(), sha1, explicit).await?;
			}
		}
		let provider = self.provider(draft.platform)?;
		warnings.extend(
			self.apply_branding(instances, instance_id, provider.as_ref(), &draft.project_id)
				.await,
		);
		tracked.progress.files = missing;
		tracked.progress.step = InstallStep::Done;
		self.settle(&tracked).await?;
		let excluded = include.iter().filter(|keep| !**keep).count();
		Ok(json!({
			"instance_id": instance_id,
			"included": included,
			"excluded": excluded,
			"failed": failures(&tracked.progress),
			"unfinished": !tracked.progress.files.is_empty(),
			"warnings": warnings,
		}))
	}

	async fn copy_mod(&self, instance_id: i64, view: &AnalyzedMod, path: &Path, draft_dir: &Path) -> Result<()> {
		let bytes = tokio::fs::read(path).await?;
		let icon = if view.has_icon {
			tokio::fs::read(draft_dir.join("icons").join(format!("{}.png", view.index)))
				.await
				.ok()
		} else {
			None
		};
		let record = NewRecord {
			instance_id,
			filename: &view.filename,
			project_id: view.project_id.as_deref(),
			version_id: view.version_id.as_deref(),
			platform: view.platform,
			kind: view.kind,
			icon,
		};
		self.add_file(&record, &bytes).await?;
		Ok(())
	}

	async fn fetch_extra(&self, extra: &ExtraFile, directory: &Path) -> Result<()> {
		if !extra.from_platform {
			ensure_trusted(&extra.url)?;
		}
		let target = safe_join(directory, &extra.relative)?;
		let checksums = Checksums { sha1: extra.sha1.as_deref(), sha256: None };
		http::download_to(&self.http, &extra.url, &target, checksums).await?;
		Ok(())
	}
}

fn include_decisions(mods: &[AnalyzedMod], decisions: &[ModDecision]) -> Vec<bool> {
	let explicit: HashMap<usize, bool> = decisions
		.iter()
		.map(|decision| (decision.index, decision.include))
		.collect();
	mods.iter()
		.map(|view| explicit.get(&view.index).copied().unwrap_or_else(|| view.auto_include()))
		.collect()
}

fn folder_decisions(folders: &[FolderChoice], decisions: &[FolderDecision]) -> HashMap<String, bool> {
	let explicit: HashMap<&str, bool> = decisions
		.iter()
		.map(|decision| (decision.name.as_str(), decision.include))
		.collect();
	folders
		.iter()
		.map(|folder| {
			let include = explicit.get(folder.name.as_str()).copied().unwrap_or(folder.include);
			(folder.name.clone(), include)
		})
		.collect()
}

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
	let path = Path::new(relative);
	if relative.is_empty() || !path.components().all(|component| matches!(component, Component::Normal(_))) {
		return Err(CommonError::Invalid(format!("unsafe path in modpack: {relative}")));
	}
	Ok(root.join(path))
}

fn missing_file(index: usize, view: &AnalyzedMod) -> PendingFile {
	let origin = match (view.platform, &view.project_id, &view.version_id) {
		(Some(platform), Some(project_id), Some(version_id)) => FileOrigin::Platform {
			platform,
			project_id: project_id.clone(),
			version_id: version_id.clone(),
		},
		_ => FileOrigin::Manual,
	};
	let target = format!("{}/{}", subdirectory(view.kind), view.filename);
	let mut file = PendingFile::new(index, view.filename.clone(), origin, Some(target));
	file.sha1 = view.sha1.clone();
	file
}
