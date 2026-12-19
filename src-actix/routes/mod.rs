pub mod account;
pub mod activity;
pub mod auth;
pub mod backup_limits;
pub mod backups;
pub mod content;
pub mod content_matching;
pub mod content_targets;
pub mod content_updates;
pub mod datapacks;
pub mod resource_packs;
pub mod database;
pub mod deleted_backups;
pub mod databases;
pub mod files;
pub mod health;
pub mod https;
pub mod hosting;
pub mod imports;
pub mod instances;
pub mod logs;
pub mod invites;
pub mod isolation;
pub mod map_proxy;
pub mod maps;
pub mod java;
pub mod system;
pub mod loaders;
pub mod members;
pub mod metrics;
pub mod migration;
pub mod modpack_installs;
pub mod modpacks;
pub mod serverpack;
pub mod streaming;
pub mod notifications;
pub mod offsite;
pub mod offsite_settings;
pub mod ports;
pub mod provisioning;
pub mod schedules;
pub mod retention;
pub mod settings;
pub mod setup;
pub mod sftp;
pub mod sso_settings;
pub mod tasks;
pub mod templates;
pub mod users;
pub mod webhooks;
pub mod worldmap;
pub mod worlds;

use actix_web::{HttpResponse, web};
use serde_json::json;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(
		web::scope("/api/v1")
			.configure(health::configure)
			.configure(setup::configure)
			.configure(sftp::configure)
			.configure(auth::configure)
			.configure(account::configure)
			.configure(users::configure)
			.configure(provisioning::configure)
			.configure(invites::configure)
			.configure(settings::configure)
			.configure(offsite_settings::configure)
			.configure(sso_settings::configure)
			.configure(https::configure)
			.configure(notifications::configure)
			.configure(java::configure)
			.configure(system::configure)
			.configure(isolation::configure)
			.configure(database::configure)
			.configure(databases::configure)
			.configure(loaders::configure)
			.configure(hosting::configure)
			.configure(instances::configure)
			.configure(files::configure)
			.configure(logs::configure)
			.configure(content_updates::configure)
			.configure(content::configure)
			.configure(content_targets::configure)
			.configure(datapacks::configure)
			.configure(resource_packs::configure)
			.configure(maps::configure)
			.configure(ports::configure)
			.configure(worldmap::configure)
			.configure(map_proxy::configure)
			.configure(content_matching::configure)
			.configure(modpacks::configure)
			.configure(modpack_installs::configure)
			.configure(serverpack::configure)
			.configure(imports::configure)
			.configure(backups::configure)
			.configure(offsite::configure)
			.configure(backup_limits::configure)
			.configure(deleted_backups::configure)
			.configure(worlds::configure)
			.configure(templates::configure)
			.configure(migration::configure)
			.configure(schedules::configure)
			.configure(members::configure)
			.configure(activity::configure)
			.configure(webhooks::configure)
			.configure(tasks::configure)
			.configure(metrics::configure)
			.configure(optional_routes)
			.service(crate::ws::socket)
			.default_service(web::to(not_found)),
	);
}

#[cfg(feature = "updater")]
fn optional_routes(cfg: &mut web::ServiceConfig) {
	crate::updater::configure(cfg);
}

#[cfg(not(feature = "updater"))]
fn optional_routes(_: &mut web::ServiceConfig) {}

async fn not_found() -> HttpResponse {
	HttpResponse::NotFound().json(json!({ "error": "not found" }))
}
