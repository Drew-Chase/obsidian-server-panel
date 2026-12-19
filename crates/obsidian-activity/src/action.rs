use serde::{Deserialize, Serialize};
use strum::{EnumIter, EnumString, IntoStaticStr};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, EnumString, IntoStaticStr, EnumIter)]
pub enum Action {
	#[serde(rename = "instance.create")]
	#[strum(serialize = "instance.create")]
	InstanceCreate,
	#[serde(rename = "instance.update")]
	#[strum(serialize = "instance.update")]
	InstanceUpdate,
	#[serde(rename = "instance.delete")]
	#[strum(serialize = "instance.delete")]
	InstanceDelete,
	#[serde(rename = "instance.install")]
	#[strum(serialize = "instance.install")]
	InstanceInstall,
	#[serde(rename = "instance.icon")]
	#[strum(serialize = "instance.icon")]
	InstanceIcon,
	#[serde(rename = "instance.banner")]
	#[strum(serialize = "instance.banner")]
	InstanceBanner,
	#[serde(rename = "instance.clone")]
	#[strum(serialize = "instance.clone")]
	InstanceClone,
	#[serde(rename = "instance.template")]
	#[strum(serialize = "instance.template")]
	InstanceTemplate,
	#[serde(rename = "instance.suspend")]
	#[strum(serialize = "instance.suspend")]
	InstanceSuspend,
	#[serde(rename = "instance.unsuspend")]
	#[strum(serialize = "instance.unsuspend")]
	InstanceUnsuspend,
	#[serde(rename = "power.start")]
	#[strum(serialize = "power.start")]
	PowerStart,
	#[serde(rename = "power.stop")]
	#[strum(serialize = "power.stop")]
	PowerStop,
	#[serde(rename = "power.restart")]
	#[strum(serialize = "power.restart")]
	PowerRestart,
	#[serde(rename = "power.kill")]
	#[strum(serialize = "power.kill")]
	PowerKill,
	#[serde(rename = "console.command")]
	#[strum(serialize = "console.command")]
	ConsoleCommand,
	#[serde(rename = "files.write")]
	#[strum(serialize = "files.write")]
	FilesWrite,
	#[serde(rename = "files.upload")]
	#[strum(serialize = "files.upload")]
	FilesUpload,
	#[serde(rename = "files.mkdir")]
	#[strum(serialize = "files.mkdir")]
	FilesMkdir,
	#[serde(rename = "files.rename")]
	#[strum(serialize = "files.rename")]
	FilesRename,
	#[serde(rename = "files.delete")]
	#[strum(serialize = "files.delete")]
	FilesDelete,
	#[serde(rename = "files.archive")]
	#[strum(serialize = "files.archive")]
	FilesArchive,
	#[serde(rename = "files.extract")]
	#[strum(serialize = "files.extract")]
	FilesExtract,
	#[serde(rename = "content.install")]
	#[strum(serialize = "content.install")]
	ContentInstall,
	#[serde(rename = "content.upload")]
	#[strum(serialize = "content.upload")]
	ContentUpload,
	#[serde(rename = "content.update")]
	#[strum(serialize = "content.update")]
	ContentUpdate,
	#[serde(rename = "content.remove")]
	#[strum(serialize = "content.remove")]
	ContentRemove,
	#[serde(rename = "content.enable")]
	#[strum(serialize = "content.enable")]
	ContentEnable,
	#[serde(rename = "content.disable")]
	#[strum(serialize = "content.disable")]
	ContentDisable,
	#[serde(rename = "backups.create")]
	#[strum(serialize = "backups.create")]
	BackupsCreate,
	#[serde(rename = "backups.restore")]
	#[strum(serialize = "backups.restore")]
	BackupsRestore,
	#[serde(rename = "backups.delete")]
	#[strum(serialize = "backups.delete")]
	BackupsDelete,
	#[serde(rename = "backups.policy")]
	#[strum(serialize = "backups.policy")]
	BackupsPolicy,
	#[serde(rename = "backups.lock")]
	#[strum(serialize = "backups.lock")]
	BackupsLock,
	#[serde(rename = "backups.unlock")]
	#[strum(serialize = "backups.unlock")]
	BackupsUnlock,
	#[serde(rename = "backups.limits")]
	#[strum(serialize = "backups.limits")]
	BackupsLimits,
	#[serde(rename = "backups.upload")]
	#[strum(serialize = "backups.upload")]
	BackupsUpload,
	#[serde(rename = "backups.offsite_delete")]
	#[strum(serialize = "backups.offsite_delete")]
	BackupsOffsiteDelete,
	#[serde(rename = "members.add")]
	#[strum(serialize = "members.add")]
	MembersAdd,
	#[serde(rename = "members.update")]
	#[strum(serialize = "members.update")]
	MembersUpdate,
	#[serde(rename = "members.remove")]
	#[strum(serialize = "members.remove")]
	MembersRemove,
	#[serde(rename = "schedules.create")]
	#[strum(serialize = "schedules.create")]
	SchedulesCreate,
	#[serde(rename = "schedules.update")]
	#[strum(serialize = "schedules.update")]
	SchedulesUpdate,
	#[serde(rename = "schedules.delete")]
	#[strum(serialize = "schedules.delete")]
	SchedulesDelete,
	#[serde(rename = "schedules.run")]
	#[strum(serialize = "schedules.run")]
	SchedulesRun,
	#[serde(rename = "webhooks.create")]
	#[strum(serialize = "webhooks.create")]
	WebhooksCreate,
	#[serde(rename = "webhooks.update")]
	#[strum(serialize = "webhooks.update")]
	WebhooksUpdate,
	#[serde(rename = "webhooks.delete")]
	#[strum(serialize = "webhooks.delete")]
	WebhooksDelete,
	#[serde(rename = "players.manage")]
	#[strum(serialize = "players.manage")]
	PlayersManage,
	#[serde(rename = "settings.properties")]
	#[strum(serialize = "settings.properties")]
	SettingsProperties,
	#[serde(rename = "settings.maps")]
	#[strum(serialize = "settings.maps")]
	SettingsMaps,
	#[serde(rename = "settings.worldmap")]
	#[strum(serialize = "settings.worldmap")]
	SettingsWorldmap,
	#[serde(rename = "settings.proxy")]
	#[strum(serialize = "settings.proxy")]
	SettingsProxy,
	#[serde(rename = "migration.start")]
	#[strum(serialize = "migration.start")]
	MigrationStart,
	#[serde(rename = "migration.rollback")]
	#[strum(serialize = "migration.rollback")]
	MigrationRollback,
}

impl Action {
	pub fn as_str(self) -> &'static str {
		self.into()
	}

	pub fn category(self) -> &'static str {
		category_of(self.as_str())
	}
}

pub fn category_of(action: &str) -> &str {
	action.split_once('.').map_or(action, |(category, _)| category)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, ToSchema, EnumString, IntoStaticStr)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum Source {
	#[default]
	Panel,
	Api,
	Sftp,
	Schedule,
	System,
}

impl Source {
	pub fn as_str(self) -> &'static str {
		self.into()
	}
}
