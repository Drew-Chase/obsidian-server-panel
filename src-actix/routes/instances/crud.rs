use actix_web::http::Uri;
use actix_web::{HttpRequest, HttpResponse, delete, get, patch, post, web};
use futures_util::future::try_join_all;
use obsidian_activity::{Action, Actor, NewActivity};
use obsidian_auth::{AuthUser as User, Permission};
use obsidian_backups::ServerRecord;
use obsidian_common::{CommonError, InstanceId};
use obsidian_instances::{CreateInstance, Instance, JoinHost, Suspension, UpdateInstance};
use serde::Deserialize;
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use super::dto::InstanceView;
use crate::auth::{AuthUser, refuse_limited_token};
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::support::request_host;
use crate::state::AppState;

async fn access(state: &AppState, user: &User, id: InstanceId, required: Permission) -> ApiResult<Permission> {
	let granted = state.auth.instance_permission(user, id).await?;
	if granted.is_empty() {
		return Err(CommonError::Forbidden("no access to this instance".into()).into());
	}
	if !granted.contains(required) {
		return Err(CommonError::Forbidden(format!("missing permission {}", required.names().join(", "))).into());
	}
	Ok(granted)
}

async fn view(state: &AppState, req: &HttpRequest, instance: Instance, permissions: Permission) -> ApiResult<InstanceView> {
	let suspension = state.instances.suspension(instance.id).await?;
	view_with(state, join_host(state, req).as_ref(), instance, permissions, suspension).await
}

/// The host players join a self-hosted panel's servers at: the public URL's, else the one this request came to.
fn join_host(state: &AppState, req: &HttpRequest) -> Option<JoinHost> {
	let public = state.public_url.get().and_then(|url| Some(url.parse::<Uri>().ok()?.authority()?.as_str().to_owned()));
	JoinHost::from_authority(&public.unwrap_or_else(|| request_host(req)))
}

async fn view_with(
	state: &AppState,
	host: Option<&JoinHost>,
	instance: Instance,
	permissions: Permission,
	suspension: Option<Suspension>,
) -> ApiResult<InstanceView> {
	let status = state.instances.status(instance.id).await?;
	let join_address = state.instances.join_address(&instance, host).await?;
	let route = (!instance.loader.is_bedrock()).then(|| state.instances.route_state(&instance.slug)).flatten();
	Ok(InstanceView { instance, status, permissions: permissions.names(), suspension, join_address, route })
}

#[utoipa::path(
	get,
	path = "/api/v1/instances",
	tag = "instances",
	responses((status = 200, description = "Instances the caller can access, with the caller's permissions", body = [InstanceView]))
)]
#[get("/instances")]
pub async fn list_instances(state: web::Data<AppState>, user: AuthUser, req: HttpRequest) -> ApiResult<HttpResponse> {
	let host = join_host(&state, &req);
	let instances = state.instances.list_for(user.id).await?;
	let suspensions = state.instances.suspensions().await?;
	let mut views = try_join_all(instances.into_iter().map(|instance| {
		let suspension = suspensions.get(&instance.id).cloned();
		async {
			let permissions = state.auth.instance_permission(&user, instance.id).await?;
			view_with(&state, host.as_ref(), instance, permissions, suspension).await
		}
	}))
	.await?;
	if user.is_limited() {
		views.retain(|view| !view.permissions.is_empty());
	}
	Ok(HttpResponse::Ok().json(views))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances",
	tag = "instances",
	request_body = CreateInstance,
	responses(
		(status = 201, description = "Instance created, installation runs as a task", body = InstanceView),
		(status = 403, description = "Instance limit reached"),
	)
)]
#[post("/instances")]
pub async fn create_instance(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: AuthUser,
	body: web::Json<CreateInstance>,
) -> ApiResult<HttpResponse> {
	let instance = state.instances.create(body.into_inner(), user.id).await?;
	crate::hosting::refresh();
	let software = format!("{} {}", instance.loader, instance.mc_version);
	state.activity.record(NewActivity::new(instance.id, user.actor(), Action::InstanceCreate).details(software));
	Ok(HttpResponse::Created().json(view(&state, &req, instance, Permission::all()).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}",
	tag = "instances",
	responses(
		(status = 200, description = "Instance with its live status and the caller's permissions", body = InstanceView),
		(status = 403, description = "The caller has no access to this instance"),
	)
)]
#[get("/instances/{id}")]
pub async fn get_instance(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	let permissions = access(&state, &user, id, Permission::empty()).await?;
	Ok(HttpResponse::Ok().json(view(&state, &req, state.instances.get(id).await?, permissions).await?))
}

#[utoipa::path(
	patch,
	path = "/api/v1/instances/{id}",
	tag = "instances",
	request_body = UpdateInstance,
	responses((status = 200, description = "Updated instance", body = InstanceView))
)]
#[patch("/instances/{id}")]
pub async fn update_instance(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<UpdateInstance>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	let permissions = access(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let update = body.into_inner();
	let changed = changed_fields(&update);
	let instance = state.instances.update(id, update).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceUpdate).details(changed));
	Ok(HttpResponse::Ok().json(view(&state, &req, instance, permissions).await?))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackupsOnDelete {
	/// Set the backups aside, so they can be restored to a new server later.
	#[default]
	Keep,
	Delete,
}

#[derive(Debug, Default, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DeleteQuery {
	/// What happens to the server's backups. They are kept unless this says otherwise.
	#[serde(default)]
	pub backups: BackupsOnDelete,
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}",
	tag = "instances",
	params(DeleteQuery),
	responses(
		(status = 204, description = "Instance and its files deleted; its backups kept or removed as asked"),
		(status = 403, description = "Only the owner or an administrator may delete"),
		(status = 409, description = "The server is running, installing or being backed up"),
	)
)]
#[delete("/instances/{id}")]
pub async fn delete_instance(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	query: web::Query<DeleteQuery>,
) -> ApiResult<HttpResponse> {
	refuse_limited_token(&user, "delete a server")?;
	let id = path.into_inner();
	let instance = state.instances.get(id).await?;
	if instance.owner_id != user.id && !user.is_admin {
		return Err(ApiError::from(CommonError::Forbidden("only the owner can delete this server".into())));
	}
	if !user.is_admin {
		ensure_not_suspended(&state, id).await?;
	}
	remove_server(&state, &instance, query.backups, user.actor()).await?;
	Ok(HttpResponse::NoContent().finish())
}

/// Refuses owner actions on a suspended server, which only an administrator may still change.
pub(crate) async fn ensure_not_suspended(state: &AppState, id: InstanceId) -> ApiResult<()> {
	match state.instances.suspension(id).await? {
		Some(_) => Err(CommonError::Forbidden("this server is suspended".into()).into()),
		None => Ok(()),
	}
}

/// Deletes a server, then keeps or removes its backups as asked.
pub(crate) async fn remove_server(state: &AppState, instance: &Instance, backups: BackupsOnDelete, actor: Actor) -> ApiResult<()> {
	let id = instance.id;
	state.content.ensure_install_idle(id).await?;
	let _backups = state.backups.try_exclusive(id)?;
	// Once the row is gone the server is deleted even if removing its files failed, so its backups are still handled.
	let deleted = match state.instances.delete(id).await {
		Err(error) if !matches!(state.instances.get(id).await, Err(CommonError::NotFound(_))) => return Err(error.into()),
		deleted => deleted,
	};
	let outcome = match backups {
		BackupsOnDelete::Keep => state.backups.keep_deleted(id, &server_record(instance)).await.map(drop),
		BackupsOnDelete::Delete => state.backups.discard_deleted(id).await,
	};
	outcome.map_err(|error| {
		tracing::error!(%error, instance = id, "the server was deleted but its backups could not be handled");
		CommonError::Other(format!("the server was deleted, but its backups could not be handled: {error}"))
	})?;
	crate::hosting::refresh();
	deleted?;
	state.activity.record(NewActivity::detached(instance.name.clone(), actor, Action::InstanceDelete));
	Ok(())
}

fn server_record(instance: &Instance) -> ServerRecord {
	ServerRecord {
		name: instance.name.clone(),
		owner_id: Some(instance.owner_id),
		loader: Some(instance.loader.to_string()),
		mc_version: Some(instance.mc_version.clone()),
		loader_version: instance.loader_version.clone(),
		imported: instance.imported,
		memory_min_mb: Some(instance.memory_min_mb),
		memory_max_mb: Some(instance.memory_max_mb),
		jvm_args: Some(instance.jvm_args.clone()),
		minecraft_args: Some(instance.minecraft_args.clone()),
	}
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/install",
	tag = "instances",
	responses(
		(status = 202, description = "Installation restarted as an 'instance.install' task", body = InstanceView),
		(status = 409, description = "The server is running or already installing"),
	)
)]
#[post("/instances/{id}/install")]
pub async fn reinstall_instance(
	state: web::Data<AppState>,
	req: HttpRequest,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: Option<web::Json<ReinstallRequest>>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	let permissions = access(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let acknowledged = body.and_then(|body| body.into_inner().script_ack);
	require_script_ack(&state, &user, id, acknowledged.as_deref()).await?;
	state.instances.reinstall(id).await?;
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceInstall));
	Ok(HttpResponse::Accepted().json(view(&state, &req, state.instances.get(id).await?, permissions).await?))
}

#[derive(Debug, Default, serde::Deserialize, utoipa::ToSchema)]
pub struct ReinstallRequest {
	#[serde(default)]
	pub script_ack: Option<String>,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/install-scripts",
	tag = "instances",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The install script report for an imported server, or null", body = Option<obsidian_content::ScriptReport>),
		(status = 403, description = "Missing settings.edit permission"),
	)
)]
#[get("/instances/{id}/install-scripts")]
pub async fn install_scripts(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	access(&state, &user, id, Permission::SETTINGS_EDIT).await?;
	let instance = state.instances.get(id).await?;
	let report = if instance.imported {
		obsidian_content::dir_report(&instance.directory)?
	} else {
		None
	};
	Ok(HttpResponse::Ok().json(report))
}

async fn require_script_ack(state: &AppState, user: &User, id: InstanceId, acknowledged: Option<&str>) -> ApiResult<()> {
	if !state.instances.get(id).await?.imported {
		return Ok(());
	}
	let Some(digest) = state.instances.current_script_digest(id).await? else {
		return Ok(());
	};
	if acknowledged != Some(digest.as_str()) {
		return Err(CommonError::Conflict("acknowledge this server's install script before reinstalling it".into()).into());
	}
	state.instances.acknowledge_scripts(id, &digest, user.id).await?;
	let details = json!({ "instance": id, "digest": digest }).to_string();
	state
		.auth
		.record_event(Some(user.id), "server_script_acknowledged", None, Some(&details))
		.await?;
	Ok(())
}

#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
pub struct NextPort {
	pub port: u16,
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/next-port",
	tag = "instances",
	responses((status = 200, description = "The port a new instance of yours gets when none is requested; it lies inside your port range when you have one", body = NextPort))
)]
#[get("/instances/next-port")]
pub async fn next_port(user: AuthUser, state: web::Data<AppState>) -> ApiResult<HttpResponse> {
	let port = state.instances.next_free_port(user.id).await?;
	Ok(HttpResponse::Ok().json(NextPort { port }))
}

fn changed_fields(update: &UpdateInstance) -> String {
	let fields = [
		("name", update.name.is_some()),
		("address", update.slug.is_some()),
		("Java arguments", update.jvm_args.is_some()),
		("server arguments", update.minecraft_args.is_some()),
		("minimum memory", update.memory_min_mb.is_some()),
		("maximum memory", update.memory_max_mb.is_some()),
		("Java runtime", update.java_runtime_id.is_some()),
		("port", update.port.is_some()),
		("UPnP", update.upnp_enabled.is_some()),
		("RCON", update.rcon_enabled.is_some()),
		("start with the panel", update.auto_start.is_some()),
		("restart after a crash", update.crash_restart.is_some()),
		("wake on join", update.wake_on_join.is_some()),
		("loader", update.loader.is_some()),
		("Minecraft version", update.mc_version.is_some()),
		("loader version", update.loader_version.is_some()),
	];
	let changed: Vec<&str> = fields.into_iter().filter(|(_, set)| *set).map(|(label, _)| label).collect();
	if changed.is_empty() { String::new() } else { format!("Changed {}", changed.join(", ")) }
}
