use actix_web::{HttpResponse, web};
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::openapi::{OpenApi as Document, SecurityRequirement};
use utoipa::{Modify, OpenApi};
use utoipa_scalar::{Scalar, Servable};

const DOCS_PATH: &str = "/api/docs";
const SPEC_PATH: &str = "/api/openapi.json";
const SCHEME: &str = "bearer";

#[derive(OpenApi)]
#[openapi(
	info(title = "Obsidian host agent", description = "Billing API: accounts, tiers and ports, with the service token."),
	paths(
		super::health,
		super::billing::create,
		super::billing::list,
		super::billing::get,
		super::billing::delete,
		super::billing::tier,
		super::billing::suspend,
		super::billing::resume,
		super::billing::rename,
		super::billing::tiers,
		super::billing::ports,
	),
	components(schemas(super::ErrorBody, super::Health, crate::registry::AccountState)),
	tags(
		(name = "accounts", description = "Create, change, suspend, resume, rename and delete account containers"),
		(name = "tiers", description = "The plans from tiers.toml"),
		(name = "ports", description = "Published host ports"),
		(name = "health", description = "Liveness"),
	),
	modifiers(&Bearer)
)]
pub struct BillingApi;

#[derive(OpenApi)]
#[openapi(
	info(title = "Obsidian host agent: panel API", description = "Called by hosted panels with their own account's token."),
	paths(super::panel::put_routes, super::panel::route_status, super::panel::account),
	components(schemas(super::ErrorBody)),
	tags((name = "panel", description = "Route sync and account limits")),
	modifiers(&Bearer)
)]
pub struct PanelApi;

struct Bearer;

impl Modify for Bearer {
	fn modify(&self, openapi: &mut Document) {
		let scheme = HttpBuilder::new().scheme(HttpAuthScheme::Bearer).description(Some("The service token for billing, or an account's panel token")).build();
		openapi.components.get_or_insert_with(Default::default).add_security_scheme(SCHEME, SecurityScheme::Http(scheme));
		openapi.security.get_or_insert_with(Vec::new).push(SecurityRequirement::new(SCHEME, Vec::<String>::new()));
	}
}

/// Both APIs in one document.
pub fn document() -> Document {
	let mut doc = BillingApi::openapi();
	doc.merge(PanelApi::openapi());
	doc
}

pub fn configure_docs(cfg: &mut web::ServiceConfig) {
	let doc = document();
	cfg.service(Scalar::with_url(DOCS_PATH, doc.clone())).app_data(web::Data::new(doc)).route(SPEC_PATH, web::get().to(spec));
}

async fn spec(doc: web::Data<Document>) -> HttpResponse {
	HttpResponse::Ok().json(doc.get_ref())
}
