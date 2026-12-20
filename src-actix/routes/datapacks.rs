use actix_multipart::Multipart;
use actix_web::{delete, get, post, put, web};
use futures_util::TryStreamExt;
use obsidian_auth::Permission;
use obsidian_common::{CommonError, InstanceId};
use obsidian_content::{DataPackList, WorldInfo};
use serde::Deserialize;
use utoipa::ToSchema;

use super::content_targets::VersionRef;
use crate::auth::{AuthUser, require_instance_perm};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

const MAX_PACK_BYTES: usize = 128 << 20;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_worlds)
		.service(list_datapacks)
		.service(install_datapack)
		.service(upload_datapack)
		.service(order_datapacks)
		.service(toggle_datapack)
		.service(remove_datapack);
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DataPackOrder {
	/// Every enabled pack's file name exactly once, highest priority first.
	pub filenames: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DataPackToggle {
	pub filename: String,
	pub enabled: bool,
}

#[derive(Debug, Deserialize)]
pub struct DataPackName {
	filename: String,
}

fn invalid(error: impl std::fmt::Display) -> ApiError {
	ApiError::from(CommonError::Invalid(error.to_string()))
}

async fn respond(state: &AppState, id: InstanceId, world: &str) -> ApiResult<web::Json<DataPackList>> {
	let active = state.instances.is_active_instance(id);
	Ok(web::Json(state.content.datapacks(active, id, world).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/datapacks/worlds",
	tag = "content",
	params(("id" = i64, Path, description = "Instance id")),
	responses(
		(status = 200, description = "World folders of the instance; the one the server loads comes first", body = Vec<WorldInfo>),
		(status = 403, description = "Missing files.read permission"),
	)
)]
#[get("/instances/{id}/datapacks/worlds")]
pub async fn list_worlds(state: web::Data<AppState>, user: AuthUser, path: web::Path<InstanceId>) -> ApiResult<web::Json<Vec<WorldInfo>>> {
	let id = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	Ok(web::Json(state.content.worlds(id).await?))
}

#[utoipa::path(
	get,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
	),
	responses(
		(status = 200, description = "Data packs of the world, enabled ones first with the highest priority on top", body = DataPackList),
		(status = 403, description = "Missing files.read permission"),
		(status = 404, description = "No such world"),
	)
)]
#[get("/instances/{id}/worlds/{world}/datapacks")]
pub async fn list_datapacks(state: web::Data<AppState>, user: AuthUser, path: web::Path<(InstanceId, String)>) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::FILES_READ).await?;
	respond(&state, id, &world).await
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
	),
	request_body = VersionRef,
	responses(
		(status = 200, description = "Installed into the world's datapacks folder", body = DataPackList),
		(status = 400, description = "The download is not a data pack"),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "Already installed or must be downloaded manually"),
	)
)]
#[post("/instances/{id}/worlds/{world}/datapacks")]
pub async fn install_datapack(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	web::Json(request): web::Json<VersionRef>,
) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	state
		.content
		.install_datapack(id, &world, request.platform, &request.project_id, &request.version_id, Some(user.id))
		.await?;
	respond(&state, id, &world).await
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks/upload",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
	),
	request_body(content = String, content_type = "multipart/form-data"),
	responses(
		(status = 200, description = "Uploaded into the world's datapacks folder", body = DataPackList),
		(status = 400, description = "Not a zip with pack.mcmeta at its top"),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "A pack with that file name exists"),
	)
)]
#[post("/instances/{id}/worlds/{world}/datapacks/upload")]
pub async fn upload_datapack(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	mut payload: Multipart,
) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let mut upload = None;
	while let Some(mut field) = payload.try_next().await.map_err(invalid)? {
		let Some(name) = field
			.content_disposition()
			.and_then(|disposition| disposition.get_filename())
			.map(str::to_owned)
		else {
			continue;
		};
		let mut bytes = Vec::new();
		while let Some(chunk) = field.try_next().await.map_err(invalid)? {
			if bytes.len() + chunk.len() > MAX_PACK_BYTES {
				return Err(invalid("the data pack is larger than 128 MB"));
			}
			bytes.extend_from_slice(&chunk);
		}
		upload = Some((name, bytes));
		break;
	}
	let (name, bytes) = upload.ok_or_else(|| invalid("upload contains no file"))?;
	state.content.upload_datapack(id, &world, &name, bytes).await?;
	respond(&state, id, &world).await
}

#[utoipa::path(
	put,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks/order",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
	),
	request_body = DataPackOrder,
	responses(
		(status = 200, description = "Load order saved to level.dat", body = DataPackList),
		(status = 400, description = "The order does not list every enabled pack once"),
		(status = 403, description = "Missing content.install permission"),
		(status = 409, description = "The server is running or the world has no level.dat yet"),
	)
)]
#[put("/instances/{id}/worlds/{world}/datapacks/order")]
pub async fn order_datapacks(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	web::Json(request): web::Json<DataPackOrder>,
) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let active = state.instances.is_active_instance(id);
	state.content.set_datapack_order(active, id, &world, &request.filenames).await?;
	respond(&state, id, &world).await
}

#[utoipa::path(
	post,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks/toggle",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
	),
	request_body = DataPackToggle,
	responses(
		(status = 200, description = "Pack enabled or disabled", body = DataPackList),
		(status = 403, description = "Missing content.install permission"),
		(status = 404, description = "No such pack"),
		(status = 409, description = "The server is running"),
	)
)]
#[post("/instances/{id}/worlds/{world}/datapacks/toggle")]
pub async fn toggle_datapack(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	web::Json(request): web::Json<DataPackToggle>,
) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_INSTALL).await?;
	let active = state.instances.is_active_instance(id);
	state.content.set_datapack_enabled(active, id, &world, &request.filename, request.enabled).await?;
	respond(&state, id, &world).await
}

#[utoipa::path(
	delete,
	path = "/api/v1/instances/{id}/worlds/{world}/datapacks",
	tag = "content",
	params(
		("id" = i64, Path, description = "Instance id"),
		("world" = String, Path, description = "World folder name"),
		("filename" = String, Query, description = "File or folder name inside the datapacks folder"),
	),
	responses(
		(status = 200, description = "Pack removed", body = DataPackList),
		(status = 403, description = "Missing content.remove permission"),
		(status = 404, description = "No such pack"),
	)
)]
#[delete("/instances/{id}/worlds/{world}/datapacks")]
pub async fn remove_datapack(
	state: web::Data<AppState>,
	user: AuthUser,
	path: web::Path<(InstanceId, String)>,
	web::Query(name): web::Query<DataPackName>,
) -> ApiResult<web::Json<DataPackList>> {
	let (id, world) = path.into_inner();
	require_instance_perm(&state, &user, id, Permission::CONTENT_REMOVE).await?;
	let active = state.instances.is_active_instance(id);
	state.content.remove_datapack(active, id, &world, &name.filename).await?;
	respond(&state, id, &world).await
}
