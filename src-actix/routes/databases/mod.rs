pub mod hosts;
pub mod instance;

use actix_web::web;

pub fn configure(cfg: &mut web::ServiceConfig) {
	hosts::configure(cfg);
	instance::configure(cfg);
}
