use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use obsidian_auth::SecretBox;
use obsidian_common::{CommonError, InstanceId, Result, UserId};
use obsidian_db::Db;
use reqwest::Url;
use tokio::sync::mpsc;

use crate::guard::{self, parse_target};
use crate::model::{MAX_NAME_CHARS, MAX_WEBHOOKS_PER_INSTANCE, NewWebhook, Webhook, WebhookDelivery, WebhookEvent, WebhookPatch};
use crate::notice::{Context, Notice};
use crate::payload;
use crate::render::{render, template_for, validate};
use crate::sender::{Outcome, Sender};
use crate::store::{Fields, Store, Stored};

const QUEUE_CAPACITY: usize = 64;
const HISTORY_LIMIT: i64 = 50;

/// Where links in messages point: the panel's public address, when one is known.
pub type BaseUrl = Arc<dyn Fn() -> Option<String> + Send + Sync>;

#[derive(Debug, Clone, Copy)]
pub struct Author {
	pub user_id: UserId,
	pub is_admin: bool,
}

pub enum TestOutcome {
	Sent(WebhookDelivery),
	RateLimited,
}

pub struct WebhookService {
	store: Store,
	secrets: SecretBox,
	sender: Sender,
	base_url: BaseUrl,
	queues: Mutex<HashMap<i64, mpsc::Sender<Arc<Notice>>>>,
}

impl WebhookService {
	pub fn new(db: Db, secrets: SecretBox, base_url: BaseUrl) -> Result<Arc<Self>> {
		Ok(Arc::new(Self { store: Store::new(db), secrets, sender: Sender::new()?, base_url, queues: Mutex::default() }))
	}

	pub async fn list(&self, instance: InstanceId) -> Result<Vec<Webhook>> {
		Ok(self.store.list(instance).await?.into_iter().map(|stored| stored.view).collect())
	}

	pub async fn create(&self, instance: InstanceId, author: Author, request: NewWebhook) -> Result<Webhook> {
		if self.store.count(instance).await? >= MAX_WEBHOOKS_PER_INSTANCE {
			return Err(CommonError::Conflict(format!("a server can have at most {MAX_WEBHOOKS_PER_INSTANCE} webhooks")));
		}
		let name = clean_name(&request.name)?;
		let templates = clean_templates(request.templates)?;
		check_events(&request.events)?;
		let url = self.accept_url(&request.url, author).await?;
		let sealed = self.secrets.seal(url.as_str().as_bytes())?;
		let hint = guard::hint(&url);
		let fields = Fields {
			name: &name,
			format: request.format,
			url_sealed: &sealed,
			url_hint: &hint,
			events: &dedup(request.events),
			templates: &templates,
			enabled: request.enabled,
			allow_private: author.is_admin,
		};
		let id = self.store.insert(instance, author.user_id, &fields).await?;
		Ok(self.store.get(instance, id).await?.view)
	}

	pub async fn update(&self, instance: InstanceId, id: i64, author: Author, patch: WebhookPatch) -> Result<Webhook> {
		let stored = self.store.get(instance, id).await?;
		let current = stored.view;
		let name = patch.name.as_deref().map(clean_name).transpose()?.unwrap_or(current.name);
		let templates = patch.templates.map(clean_templates).transpose()?.unwrap_or(current.templates);
		let events = match patch.events {
			Some(events) => {
				check_events(&events)?;
				dedup(events)
			}
			None => current.events,
		};
		let (sealed, hint, allow_private) = match patch.url.as_deref().map(str::trim).filter(|url| !url.is_empty()) {
			Some(raw) => {
				let url = self.accept_url(raw, author).await?;
				(self.secrets.seal(url.as_str().as_bytes())?, guard::hint(&url), author.is_admin)
			}
			None => (stored.url_sealed, current.url_hint, current.private_allowed),
		};
		let fields = Fields {
			name: &name,
			format: patch.format.unwrap_or(current.format),
			url_sealed: &sealed,
			url_hint: &hint,
			events: &events,
			templates: &templates,
			enabled: patch.enabled.unwrap_or(current.enabled),
			allow_private,
		};
		self.store.update(id, &fields).await?;
		Ok(self.store.get(instance, id).await?.view)
	}

	pub async fn delete(&self, instance: InstanceId, id: i64) -> Result<Webhook> {
		let stored = self.store.get(instance, id).await?;
		self.store.delete(id).await?;
		self.queues.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
		Ok(stored.view)
	}

	pub async fn deliveries(&self, instance: InstanceId, id: i64) -> Result<Vec<WebhookDelivery>> {
		self.store.get(instance, id).await?;
		self.store.deliveries(id, HISTORY_LIMIT).await
	}

	pub async fn preview(&self, instance: InstanceId, event: WebhookEvent, template: Option<&str>) -> Result<String> {
		let template = template.map(str::trim).filter(|template| !template.is_empty()).unwrap_or(event.default_template());
		validate(event, template)?;
		let server = self.store.instance_name(instance).await?.unwrap_or_default();
		let base = (self.base_url)();
		render(template, &Context::new(&Notice::sample(instance, event), &server, base.as_deref()))
	}

	/// Sends sample values right away, outside the queue, so the result can be shown to whoever pressed the button.
	pub async fn test(&self, instance: InstanceId, id: i64, event: Option<WebhookEvent>) -> Result<TestOutcome> {
		let stored = self.store.get(instance, id).await?;
		let event = event.or_else(|| stored.view.events.first().copied()).unwrap_or(WebhookEvent::ServerStarted);
		if !self.sender.try_turn(id) {
			return Ok(TestOutcome::RateLimited);
		}
		let notice = Notice::sample(instance, event);
		Ok(TestOutcome::Sent(self.deliver(&stored, &notice, true).await?))
	}

	/// Queues the notice for every webhook of the server that wants it. Each webhook has its own queue, so a slow one holds up no other.
	pub fn dispatch(self: &Arc<Self>, notice: Notice) {
		let service = Arc::clone(self);
		tokio::spawn(async move {
			let hooks = match service.store.subscribed(notice.instance_id, notice.event).await {
				Ok(hooks) => hooks,
				Err(error) => {
					tracing::warn!(%error, instance = notice.instance_id, "could not look up webhooks");
					return;
				}
			};
			let notice = Arc::new(notice);
			for hook in hooks {
				service.enqueue(hook, Arc::clone(&notice));
			}
		});
	}

	fn enqueue(self: &Arc<Self>, hook: i64, notice: Arc<Notice>) {
		let mut queues = self.queues.lock().unwrap_or_else(PoisonError::into_inner);
		let queue = queues.entry(hook).or_insert_with(|| self.spawn_worker(hook));
		let notice = match queue.try_send(notice) {
			Ok(()) => return,
			Err(mpsc::error::TrySendError::Full(_)) => {
				tracing::warn!(webhook = hook, "dropped a webhook message because too many are waiting");
				return;
			}
			Err(mpsc::error::TrySendError::Closed(notice)) => notice,
		};
		let queue = self.spawn_worker(hook);
		let _ = queue.try_send(notice);
		queues.insert(hook, queue);
	}

	fn spawn_worker(self: &Arc<Self>, hook: i64) -> mpsc::Sender<Arc<Notice>> {
		let (queue, mut waiting) = mpsc::channel::<Arc<Notice>>(QUEUE_CAPACITY);
		let service = Arc::clone(self);
		tokio::spawn(async move {
			while let Some(notice) = waiting.recv().await {
				service.sender.wait_turn(hook).await;
				if let Err(error) = service.deliver_queued(hook, &notice).await {
					tracing::warn!(%error, webhook = hook, "could not deliver a webhook message");
				}
			}
		});
		queue
	}

	/// Reads the webhook again, so a change or removal made while the message waited is respected.
	async fn deliver_queued(&self, hook: i64, notice: &Notice) -> Result<()> {
		let Some(stored) = self.store.find(hook).await? else {
			self.queues.lock().unwrap_or_else(PoisonError::into_inner).remove(&hook);
			return Ok(());
		};
		if stored.view.enabled && stored.view.events.contains(&notice.event) {
			self.deliver(&stored, notice, false).await?;
		}
		Ok(())
	}

	async fn deliver(&self, stored: &Stored, notice: &Notice, test: bool) -> Result<WebhookDelivery> {
		let hook = &stored.view;
		let server = self.store.instance_name(hook.instance_id).await?.unwrap_or_default();
		let base = (self.base_url)();
		let context = Context::new(notice, &server, base.as_deref());
		let (message, outcome) = match render(template_for(hook.templates.get(&notice.event), notice.event), &context) {
			Ok(message) => {
				let outcome = match self.open_url(stored) {
					Ok(url) => {
						let body = payload::body(hook.format, notice, &context, &message);
						self.sender.send(&url, hook.private_allowed, &body).await
					}
					Err(error) => Outcome { error: Some(error.to_string()), ..Outcome::default() },
				};
				(message, outcome)
			}
			Err(error) => (String::new(), Outcome { error: Some(error.to_string()), ..Outcome::default() }),
		};
		self.store.record(hook.id, notice.event, test, &message, &outcome).await
	}

	fn open_url(&self, stored: &Stored) -> Result<Url> {
		let bytes = self.secrets.open(&stored.url_sealed)?;
		let raw = String::from_utf8(bytes).map_err(|_| CommonError::Other("the saved address is damaged".into()))?;
		parse_target(&raw)
	}

	async fn accept_url(&self, raw: &str, author: Author) -> Result<Url> {
		let url = parse_target(raw)?;
		if !author.is_admin {
			guard::ensure_public(&url).await?;
		}
		Ok(url)
	}
}

fn clean_name(name: &str) -> Result<String> {
	let name = name.trim();
	if name.is_empty() {
		return Err(CommonError::Invalid("give the webhook a name".into()));
	}
	if name.chars().count() > MAX_NAME_CHARS {
		return Err(CommonError::Invalid(format!("the name is longer than {MAX_NAME_CHARS} characters")));
	}
	Ok(name.to_owned())
}

fn check_events(events: &[WebhookEvent]) -> Result<()> {
	if events.is_empty() {
		return Err(CommonError::Invalid("choose at least one event".into()));
	}
	Ok(())
}

fn dedup(mut events: Vec<WebhookEvent>) -> Vec<WebhookEvent> {
	events.sort_unstable();
	events.dedup();
	events
}

/// Blank templates mean "use the default", so they are not stored.
fn clean_templates(templates: BTreeMap<WebhookEvent, String>) -> Result<BTreeMap<WebhookEvent, String>> {
	let mut kept = BTreeMap::new();
	for (event, template) in templates {
		let template = template.trim();
		if template.is_empty() || template == event.default_template() {
			continue;
		}
		validate(event, template)?;
		kept.insert(event, template.to_owned());
	}
	Ok(kept)
}
