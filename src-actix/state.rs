use std::sync::Arc;

use chrono_tz::Tz;
use color_eyre::Result;
use color_eyre::eyre::eyre;
use obsidian_activity::ActivityLog;
use obsidian_auth::{AuthService, OidcConfig, SecretBox};
use obsidian_backups::{BackupStore, OffsiteConfig};
use obsidian_common::{EventBus, Paths, TaskRegistry, TopicDemand};
use obsidian_content::{ContentManager, ServerActivity};
use obsidian_databases::DatabaseManager;
use obsidian_db::Db;
use obsidian_instances::{DirSizes, InstanceManager};
use obsidian_metrics::MetricsStore;
use obsidian_java::JavaManager;
use obsidian_migration::MigrationManager;
use obsidian_net::UpnpManager;
use obsidian_scheduler::Scheduler;
use obsidian_webhooks::WebhookService;
use obsidian_templates::TemplateManager;
use obsidian_worldmap_service::WorldMapService;
use obsidian_worlds::WorldManager;

use crate::auth::LoginLimiter;
use crate::config::Config;
use crate::crash_notice::CrashNotice;
use crate::schedule_notice::ScheduleNotice;
use crate::database_cleanup::DatabaseCleanup;
use crate::https::HttpsStatus;
use crate::offsite_jobs::OffsiteJobs;
use crate::routes::offsite_settings::OFFSITE_SETTING;
use crate::public_url::PublicUrl;
use crate::schedule_executor::ScheduleExecutor;
use crate::start_hook::StartHook;
use crate::wake_activity::WakeActivity;

#[derive(Clone)]
pub struct AppState {
	pub config: Arc<Config>,
	pub paths: Arc<Paths>,
	pub db: Db,
	pub bus: EventBus,
	pub tasks: TaskRegistry,
	pub auth: Arc<AuthService>,
	pub activity: ActivityLog,
	pub java: Arc<JavaManager>,
	pub instances: Arc<InstanceManager>,
	pub content: Arc<ContentManager>,
	pub backups: Arc<BackupStore>,
	pub offsite: Arc<OffsiteJobs>,
	pub databases: Arc<DatabaseManager>,
	pub scheduler: Arc<Scheduler>,
	pub migrations: Arc<MigrationManager>,
	pub worldmap: Arc<WorldMapService>,
	pub worlds: Arc<WorldManager>,
	pub dir_sizes: DirSizes,
	pub templates: Arc<TemplateManager>,
	pub demand: TopicDemand,
	pub public_url: PublicUrl,
	pub webhooks: Arc<WebhookService>,
	pub login_limiter: LoginLimiter,
	pub https: HttpsStatus,
}

impl AppState {
	pub async fn new(config: Config) -> Result<Self> {
		let paths = Paths::new(&config.data_dir)?;
		let db = Db::open(&paths).await?;
		let bus = EventBus::new();
		let activity = ActivityLog::new(db.clone(), bus.clone());
		let tasks = TaskRegistry::new(bus.clone());
		let java = Arc::new(JavaManager::new(db.clone(), paths.clone()));
		let upnp = Arc::new(if config.hosted.is_some() { UpnpManager::disabled() } else { UpnpManager::new() });
		let instances = Arc::new(InstanceManager::new(
			db.clone(),
			paths.clone(),
			bus.clone(),
			tasks.clone(),
			Arc::clone(&java),
			Arc::clone(&upnp),
			MetricsStore::open(&paths.metrics_file()).await?,
		));
		if config.sandbox {
			instances.enable_sandbox();
		}
		crate::routes::isolation::announce(&instances);
		if let Some(hosted) = &config.hosted {
			instances.set_hosting(hosted.hosting());
		}
		if let Some(limit) = config.memory_limit_mb {
			instances.set_memory_limit(limit);
		}
		let content = Arc::new(ContentManager::new(db.clone(), paths.clone(), tasks.clone()));
		content.set_server_activity(Arc::clone(&instances) as Arc<dyn ServerActivity>);
		let secrets = SecretBox::load_or_create(paths.data_dir())?;
		let databases = Arc::new(DatabaseManager::new(db.clone(), secrets.clone(), paths.clone(), config.database_limit));
		databases.sync_managed_host(config.database_host.as_deref()).await?;
		let auth = Arc::new(AuthService::new(db.clone(), bus.clone(), secrets));
		if let Some(token) = config.service_token.as_deref()
			&& let Err(error) = auth.pin_service_token(token)
		{
			tracing::error!(%error, "the service token from the environment is ignored");
		}
		if let Some(oidc) = config.oidc.clone() {
			match oidc.normalized() {
				Ok(oidc) => auth.pin_oidc(oidc),
				Err(error) => {
					tracing::error!(%error, "single sign-on from OBSIDIAN_OIDC_* is off until it is fixed");
					auth.pin_oidc(OidcConfig { enabled: false, ..OidcConfig::default() });
				}
			}
		}
		let backups_dir = match &config.backups_dir {
			Some(dir) => paths.data_dir.join(dir),
			None => BackupStore::saved_location(&db).await?.unwrap_or_else(|| paths.backups_dir.clone()),
		};
		let backups = Arc::new(BackupStore::open(backups_dir, db.clone()).await?);
		let offsite_target = match &config.s3 {
			Some(s3) => Some(s3.clone()),
			None => auth.secret_setting::<OffsiteConfig>(OFFSITE_SETTING).await.unwrap_or_else(|error| {
				tracing::error!(%error, "the saved off-site backup settings cannot be read");
				None
			}),
		};
		if let Err(error) = backups.set_offsite(offsite_target) {
			tracing::error!(%error, "off-site backups stay off until their settings are fixed");
		}
		let offsite = Arc::new(OffsiteJobs::new(tasks.clone(), Arc::clone(&backups), bus.clone(), Arc::clone(&auth)));
		let timezone = auth.setting(crate::routes::settings::TIMEZONE_KEY).await?.unwrap_or_else(|| config.timezone.clone());
		let tz: Tz = timezone.parse().map_err(|_| eyre!("unknown timezone `{timezone}`"))?;
		instances.set_timezone(tz.name());
		let executor = Arc::new(ScheduleExecutor::new(
			Arc::clone(&instances),
			Arc::clone(&backups),
			Arc::clone(&databases),
			Arc::clone(&content),
			tasks.clone(),
			bus.clone(),
			activity.clone(),
			Arc::clone(&offsite),
		));
		let scheduler = Arc::new(Scheduler::new(db.clone(), bus.clone(), executor, Arc::new(ScheduleNotice::new(Arc::clone(&auth))), tz));
		let migrations = Arc::new(MigrationManager::new(
			db.clone(),
			tasks.clone(),
			Arc::clone(&instances),
			Arc::clone(&content),
			Arc::clone(&backups),
		));
		migrations.recover().await?;
		content.recover_installs().await?;
		let worlds = Arc::new(WorldManager::new(Arc::clone(&instances), Arc::clone(&backups), tasks.clone(), bus.clone()));
		let templates = Arc::new(TemplateManager::new(
			db.clone(),
			Arc::clone(&instances),
			Arc::clone(&content),
			Arc::clone(&backups),
			tasks.clone(),
		));
		if let (Some(username), Some(password)) = (&config.admin.username, &config.admin.password) {
			auth.bootstrap_admin(username, config.admin.email.as_deref(), password).await?;
		}
		let demand = TopicDemand::default();
		let worldmap = WorldMapService::new(
			db.clone(),
			Arc::new(paths.clone()),
			Arc::clone(&java),
			(*instances).clone(),
			tasks.clone(),
			bus.clone(),
			demand.clone(),
		)?;
		let public_url = PublicUrl::load(config.public_url.as_deref(), &auth).await?;
		let link = public_url.clone();
		let webhooks = WebhookService::new(db.clone(), auth.secrets().clone(), Arc::new(move || link.get()))?;
		let https = HttpsStatus::new(&config);
		let state = Self {
			config: Arc::new(config),
			paths: Arc::new(paths),
			db,
			bus,
			tasks,
			auth,
			activity,
			java,
			instances,
			content,
			backups,
			offsite,
			databases,
			scheduler,
			migrations,
			worldmap,
			worlds,
			dir_sizes: DirSizes::default(),
			templates,
			demand,
			public_url,
			webhooks,
			login_limiter: LoginLimiter::default(),
			https,
		};
		state.instances.set_pre_start_hook(Arc::new(StartHook::new(state.clone())));
		state.instances.set_crash_hook(Arc::new(CrashNotice::new(Arc::clone(&state.auth))));
		state.instances.set_delete_hook(Arc::new(DatabaseCleanup::new(Arc::clone(&state.databases), Arc::clone(&state.auth))));
		state.instances.set_wake_hook(Arc::new(WakeActivity::new(state.activity.clone())));
		state.worldmap.start();
		Ok(state)
	}
}
