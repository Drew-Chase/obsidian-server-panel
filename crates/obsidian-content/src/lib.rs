mod archive;
mod http;
mod icon;
mod manager;
mod model;
mod modpack;
mod metadata;
mod platform;
mod platforms;
mod range;
pub mod render;
mod serverimport;
mod serverpack;
#[cfg(test)]
mod tests;

pub use icon::mime as icon_mime;
pub use modpack::{FileOrigin, InstallSource, InstallStep, PendingFile, UnfinishedInstall};
pub use manager::{
	ContentManager, ContentRecord, DataPack, DataPackList, GeyserSetup, WorldInfo, ContentRelations, ContentSource, DependencyEntry, DependentEntry, InstalledWorld, MatchSummary,
	PortableContent, QuickAdded, PublicBase, ResourcePack, ResourcePackList, ServerActivity, StagedFailure, StagedReport,
};
pub use model::{
	Category, CategoryGroup, Compatibility, CompatibilityEntry, ContentUpdate, DependencyKind, Facets, GalleryImage, InstallRequest,
	ContentSettings, InstalledContent, ModpackRequest, PackSource, PlannedDependency, PreviousVersion, ReleaseChannel, StagedChange, ServerPackRequest, Project, ProjectDetail, ProjectLinks, ProjectVersion, SearchPage,
	SearchQuery, Side, Upgrade, VersionDependency, VersionFilter,
};
pub use platform::{ContentPlatform, Kind, Platform};
pub use serverimport::{ImportAnalysis, ImportRequest, LaunchCandidate, ScriptReport, ScriptView, dir_report};
pub use serverpack::{
	AnalysisResult, AnalyzeRequest, AnalyzedMod, DetectedSide, ExportRequest, FolderChoice, FolderDecision, Lean, ModDecision,
};

pub const CURSEFORGE_API_KEY: Option<&str> = option_env!("CURSEFORGE_API_KEY");
