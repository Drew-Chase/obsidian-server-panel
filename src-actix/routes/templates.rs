use actix_web::{HttpResponse, delete, get, patch, post, web};
use obsidian_activity::{Action, NewActivity};
use obsidian_auth::Permission;
use obsidian_common::InstanceId;
use obsidian_templates::{
	CloneRequest, CopyStarted, CreateFromTemplateRequest, SaveTemplateRequest, Template, TemplateList, UpdateTemplateRequest,
};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::routes::activity::record_created_by_task;
use crate::state::AppState;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(clone_instance)
		.service(save_template)
		.service(list_templates)
		.service(update_template)
		.service(delete_template)
		.service(create_from_template);
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/clone",
	tag = "templates",
	params(("id" = i64, Path, description = "Instance to copy")),
	request_body = CloneRequest,
	responses(
		(status = 202, description = "The copy runs as an 'instance.clone' task whose result holds the new instance_id", body = CopyStarted),
		(status = 400, description = "Invalid name, or the EULA was not accepted"),
		(status = 403, description = "Missing files.read, or the caller's instance limit is reached"),
		(status = 409, description = "Another backup, restore or copy of the server is running"),
	)
)]
#[post("/instances/{id}/clone")]
pub async fn clone_instance(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(request): web::Json<CloneRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	let source = state.instances.get(id).await?.name;
	let pending = state.templates.begin_clone(id, request, user.id).await?;
	let task_id = pending.task_id();
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceClone).target(pending.name()));
	record_created_by_task(&state, task_id, user.actor(), format!("Cloned from {source}"));
	let templates = state.templates.clone();
	tokio::spawn(async move { templates.run_clone(pending).await });
	Ok(HttpResponse::Accepted().json(CopyStarted { task_id }))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/templates",
	tag = "templates",
	params(("id" = i64, Path, description = "Instance to save as a template")),
	request_body = SaveTemplateRequest,
	responses(
		(status = 202, description = "The template is saved by a 'template.save' task whose result holds the template_id", body = CopyStarted),
		(status = 400, description = "Invalid name or description"),
		(status = 403, description = "Missing files.read"),
		(status = 409, description = "Another backup, restore or copy of the server is running"),
	)
)]
#[post("/instances/{id}/templates")]
pub async fn save_template(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	web::Json(request): web::Json<SaveTemplateRequest>,
) -> ApiResult<HttpResponse> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	let pending = state.templates.begin_save(id, request, user.id).await?;
	let task_id = pending.task_id();
	state.activity.record(NewActivity::new(id, user.actor(), Action::InstanceTemplate).target(pending.name()));
	let templates = state.templates.clone();
	tokio::spawn(async move { templates.run_save(pending).await });
	Ok(HttpResponse::Accepted().json(CopyStarted { task_id }))
}

#[utoipa::path(
	get,
	path = "/api/v1/templates",
	tag = "templates",
	responses((status = 200, description = "The caller's templates and every shared one; administrators see all", body = TemplateList))
)]
#[get("/templates")]
pub async fn list_templates(state: web::Data<AppState>, user: AuthUser) -> ApiResult<web::Json<TemplateList>> {
	Ok(web::Json(state.templates.list(user.id, user.is_admin).await?))
}

#[utoipa::path(
	patch,
	path = "/api/v1/templates/{id}",
	tag = "templates",
	params(("id" = i64, Path, description = "Template id")),
	request_body = UpdateTemplateRequest,
	responses(
		(status = 200, description = "Updated template", body = Template),
		(status = 403, description = "Only the creator or an administrator can change a template"),
		(status = 404, description = "No such template, or the caller cannot see it"),
	)
)]
#[patch("/templates/{id}")]
pub async fn update_template(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
	web::Json(patch): web::Json<UpdateTemplateRequest>,
) -> ApiResult<web::Json<Template>> {
	Ok(web::Json(state.templates.update(path.into_inner(), patch, user.id, user.is_admin).await?))
}

#[utoipa::path(
	delete,
	path = "/api/v1/templates/{id}",
	tag = "templates",
	params(("id" = i64, Path, description = "Template id")),
	responses(
		(status = 204, description = "Template and its files deleted; servers made from it are untouched"),
		(status = 403, description = "Only the creator or an administrator can delete a template"),
		(status = 404, description = "No such template, or the caller cannot see it"),
	)
)]
#[delete("/templates/{id}")]
pub async fn delete_template(state: web::Data<AppState>, user: AuthUser, path: web::Path<i64>) -> ApiResult<HttpResponse> {
	state.templates.delete(path.into_inner(), user.id, user.is_admin).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	post,
	path = "/api/v1/templates/{id}/servers",
	tag = "templates",
	params(("id" = i64, Path, description = "Template id")),
	request_body = CreateFromTemplateRequest,
	responses(
		(status = 202, description = "The server is created by a 'template.create' task whose result holds the new instance_id", body = CopyStarted),
		(status = 400, description = "Invalid name, or the EULA was not accepted"),
		(status = 403, description = "The caller's instance limit is reached"),
		(status = 404, description = "No such template, or the caller cannot see it"),
		(status = 409, description = "The template's files are missing, or the port is taken"),
	)
)]
#[post("/templates/{id}/servers")]
pub async fn create_from_template(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<i64>,
	web::Json(request): web::Json<CreateFromTemplateRequest>,
) -> ApiResult<HttpResponse> {
	let pending = state.templates.begin_create(path.into_inner(), request, user.id, user.is_admin).await?;
	let task_id = pending.task_id();
	record_created_by_task(&state, task_id, user.actor(), format!("Created from the template {}", pending.template_name()));
	let templates = state.templates.clone();
	tokio::spawn(async move { templates.run_create(pending).await });
	Ok(HttpResponse::Accepted().json(CopyStarted { task_id }))
}
