use actix_web::{HttpResponse, delete, get, post, put, web};
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_databases::{DatabaseLimit, DatabaseOverview, InstanceDatabase, NewDatabase};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use crate::auth::{AuthUser, require_instance_perm};
use crate::error::ApiResult;
use crate::state::AppState;

#[derive(Debug, Deserialize, IntoParams)]
pub struct RemoveQuery {
	/// Administrators only: forget the database even when its host can't remove it.
	#[serde(default)]
	pub force: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LimitUpdate {
	/// `null` returns the server to the panel default.
	pub limit: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportStarted {
	pub task_id: u64,
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_databases)
		.service(create_database)
		.service(rotate_password)
		.service(import_dump)
		.service(remove_database)
		.service(set_limit);
}

async fn require(state: &AppState, user: &AuthUser, instance: InstanceId) -> ApiResult<()> {
	require_instance_perm(state, user, instance, Permission::DATABASES_MANAGE).await
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/databases",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "The server's databases with credentials, its limit and the hosts to pick from", body = DatabaseOverview),
		(status = 403, description = "Missing databases.manage"),
	)
)]
#[get("/instances/{id}/databases")]
pub async fn list_databases(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
) -> ApiResult<web::Json<DatabaseOverview>> {
	let instance = path.into_inner();
	require(&state, &user, instance).await?;
	Ok(web::Json(state.databases.overview(instance).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/databases",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = NewDatabase,
	responses(
		(status = 201, description = "Database and account created on the host", body = InstanceDatabase),
		(status = 400, description = "Invalid name or remote"),
		(status = 403, description = "Missing databases.manage"),
		(status = 409, description = "The server or the host has reached its limit, or the name is taken"),
		(status = 502, description = "The host could not be reached or refused"),
	)
)]
#[post("/instances/{id}/databases")]
pub async fn create_database(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<NewDatabase>,
) -> ApiResult<HttpResponse> {
	let instance = path.into_inner();
	require(&state, &user, instance).await?;
	state.instances.get(instance).await?;
	Ok(HttpResponse::Created().json(state.databases.create(instance, body.into_inner()).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/databases/{db}/rotate",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id"), ("db" = i64, Path, description = "Database id")),
	responses(
		(status = 200, description = "New password set on the host", body = InstanceDatabase),
		(status = 403, description = "Missing databases.manage"),
		(status = 502, description = "The host could not be reached or refused"),
	)
)]
#[post("/instances/{id}/databases/{db}/rotate")]
pub async fn rotate_password(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
) -> ApiResult<web::Json<InstanceDatabase>> {
	let (instance, database) = path.into_inner();
	require(&state, &user, instance).await?;
	Ok(web::Json(state.databases.rotate(instance, database).await?))
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/databases/{db}/import",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id"), ("db" = i64, Path, description = "Database id")),
	responses(
		(status = 202, description = "Loading the dump in the server folder as a 'database_import' task", body = ImportStarted),
		(status = 403, description = "Missing databases.manage"),
	)
)]
#[post("/instances/{id}/databases/{db}/import")]
pub async fn import_dump(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
) -> ApiResult<HttpResponse> {
	let (instance, database) = path.into_inner();
	require(&state, &user, instance).await?;
	let name = state
		.databases
		.overview(instance)
		.await?
		.databases
		.into_iter()
		.find(|row| row.id == database)
		.ok_or_else(|| CommonError::NotFound(format!("database {database}")))?
		.name;
	let task = state.tasks.create("database_import", format!("Import the dump of {name}"), Some(user.id));
	let task_id = task.id();
	let databases = state.databases.clone();
	tokio::spawn(async move {
		match task.cancellable(databases.import(instance, database)).await {
			Ok(()) => task.finish(json!({ "database": name })),
			Err(error) => task.fail(error),
		}
	});
	Ok(HttpResponse::Accepted().json(ImportStarted { task_id }))
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/databases/{db}",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id"), ("db" = i64, Path, description = "Database id"), RemoveQuery),
	responses(
		(status = 204, description = "Database and its account dropped from the host"),
		(status = 403, description = "Missing databases.manage, or force without being an administrator"),
		(status = 502, description = "The host could not be reached or refused"),
	)
)]
#[delete("/instances/{id}/databases/{db}")]
pub async fn remove_database(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, i64)>,
	query: web::Query<RemoveQuery>,
) -> ApiResult<HttpResponse> {
	let (instance, database) = path.into_inner();
	require(&state, &user, instance).await?;
	if query.force && !user.is_admin {
		return Err(CommonError::Forbidden("only an administrator can forget a database its host still has".into()).into());
	}
	state.databases.remove(instance, database, query.force).await?;
	Ok(HttpResponse::NoContent().finish())
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/database-limit",
	tag = "databases",
	params(("id" = i64, Path, description = "Instance id")),
	request_body = LimitUpdate,
	responses(
		(status = 200, description = "How many databases the server may have", body = DatabaseLimit),
		(status = 403, description = "Administrator only"),
	)
)]
#[put("/instances/{id}/database-limit")]
pub async fn set_limit(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<InstanceId>,
	body: web::Json<LimitUpdate>,
) -> ApiResult<web::Json<DatabaseLimit>> {
	let instance = path.into_inner();
	if !user.is_admin {
		return Err(CommonError::Forbidden("only an administrator can change a server's database limit".into()).into());
	}
	state.instances.get(instance).await?;
	Ok(web::Json(state.databases.set_limit(instance, body.limit).await?))
}
