use std::str::FromStr;

use actix_web::{HttpResponse, get, web};
use obsidian_common::{CommonError, Loader};
use obsidian_loaders::{LOADER_KINDS, loader};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::auth::AuthUser;
use crate::error::ApiResult;

#[utoipa::path(
	get,
	path = "/api/v1/loaders",
	tag = "loaders",
	responses((status = 200, description = "Server loader kinds this host can run. Bedrock is listed only on Linux and Windows on x86-64.", body = Vec<String>))
)]
#[get("/loaders")]
pub async fn list_loaders(_user: AuthUser) -> ApiResult<HttpResponse> {
	let kinds: Vec<String> = LOADER_KINDS
		.iter()
		.filter(|kind| !kind.is_bedrock() || obsidian_loaders::bedrock_supported())
		.map(ToString::to_string)
		.collect();
	Ok(HttpResponse::Ok().json(kinds))
}

#[utoipa::path(
	get,
	path = "/api/v1/loaders/{kind}/versions",
	tag = "loaders",
	params(
		("kind" = String, Path, description = "Loader kind, e.g. fabric"),
		("include_snapshots" = Option<bool>, Query, description = "Also list snapshot versions"),
	),
	responses(
		(status = 200, description = "Minecraft versions supported by the loader", body = Vec<String>),
		(status = 400, description = "Unknown loader kind")
	)
)]
#[get("/loaders/{kind}/versions")]
pub async fn minecraft_versions(
	_user: AuthUser,
	kind: web::Path<String>,
	web::Query(params): web::Query<MinecraftVersionsParams>,
) -> ApiResult<HttpResponse> {
	let server_loader = loader(parse_kind(&kind)?);
	let versions = if params.include_snapshots {
		server_loader.mc_versions_with_snapshots().await?
	} else {
		server_loader.mc_versions().await?
	};
	Ok(HttpResponse::Ok().json(versions))
}

#[derive(Debug, Deserialize)]
pub struct MinecraftVersionsParams {
	#[serde(default)]
	include_snapshots: bool,
}

#[utoipa::path(
	get,
	path = "/api/v1/loaders/{kind}/versions/{mc}",
	tag = "loaders",
	params(
		("kind" = String, Path, description = "Loader kind, e.g. fabric"),
		("mc" = String, Path, description = "Minecraft version")
	),
	responses(
		(status = 200, description = "Loader versions for the Minecraft version", body = Vec<String>),
		(status = 400, description = "Unknown loader kind or invalid version")
	)
)]
#[get("/loaders/{kind}/versions/{mc}")]
pub async fn loader_versions(_user: AuthUser, path: web::Path<(String, String)>) -> ApiResult<HttpResponse> {
	let (kind, mc) = path.into_inner();
	let versions = loader(parse_kind(&kind)?).loader_versions(&mc).await?;
	Ok(HttpResponse::Ok().json(versions))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UnavailableVersion {
	version: String,
	/// Why it cannot be installed, in a sentence.
	reason: String,
}

#[utoipa::path(
	get,
	path = "/api/v1/loaders/{kind}/unavailable",
	tag = "loaders",
	params(("kind" = String, Path, description = "Loader kind, e.g. forge")),
	responses(
		(status = 200, description = "The listed Minecraft versions that cannot be installed, each with the reason", body = Vec<UnavailableVersion>),
		(status = 400, description = "Unknown loader kind")
	)
)]
#[get("/loaders/{kind}/unavailable")]
pub async fn unavailable_versions(_user: AuthUser, kind: web::Path<String>) -> ApiResult<HttpResponse> {
	let server_loader = loader(parse_kind(&kind)?);
	let mut unavailable = Vec::new();
	for version in server_loader.mc_versions().await? {
		if let Some(reason) = server_loader.unavailable(&version).await? {
			unavailable.push(UnavailableVersion { version, reason });
		}
	}
	Ok(HttpResponse::Ok().json(unavailable))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LoaderBuildBody {
	version: String,
	/// False for alpha, beta and experimental builds, which are only installed when chosen by name.
	stable: bool,
}

#[utoipa::path(
	get,
	path = "/api/v1/loaders/{kind}/builds/{mc}",
	tag = "loaders",
	params(
		("kind" = String, Path, description = "Loader kind, e.g. paper"),
		("mc" = String, Path, description = "Minecraft version")
	),
	responses(
		(status = 200, description = "Loader builds for the Minecraft version, newest first, each marked stable or not", body = Vec<LoaderBuildBody>),
		(status = 400, description = "Unknown loader kind or invalid version")
	)
)]
#[get("/loaders/{kind}/builds/{mc}")]
pub async fn loader_builds(_user: AuthUser, path: web::Path<(String, String)>) -> ApiResult<HttpResponse> {
	let (kind, mc) = path.into_inner();
	let builds = loader(parse_kind(&kind)?).loader_builds(&mc).await?;
	let body: Vec<LoaderBuildBody> = builds.into_iter().map(|build| LoaderBuildBody { version: build.version, stable: build.stable }).collect();
	Ok(HttpResponse::Ok().json(body))
}

fn parse_kind(kind: &str) -> ApiResult<Loader> {
	Loader::from_str(kind).map_err(|_| CommonError::Invalid(format!("unknown loader '{kind}'")).into())
}

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(list_loaders).service(minecraft_versions).service(unavailable_versions).service(loader_versions).service(loader_builds);
}
