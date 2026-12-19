pub mod crud;
pub mod history;
pub mod dto;
pub mod extra_ports;
pub mod geyser;
pub mod launch;
pub mod media;
pub mod players;
pub mod power;
pub mod properties;
pub mod proxy;
pub mod transfer;
pub mod upnp;

use actix_web::web;

pub fn configure(cfg: &mut web::ServiceConfig) {
	cfg.service(crud::list_instances)
		.service(crud::next_port)
		.service(crud::create_instance)
		.service(crud::get_instance)
		.service(crud::update_instance)
		.service(crud::delete_instance)
		.service(transfer::transfer_instance)
		.service(crud::reinstall_instance)
		.service(crud::install_scripts)
		.service(power::power)
		.service(power::send_command)
		.service(power::console)
		.service(power::stats)
		.service(history::stats_history)
		.service(properties::get_properties)
		.service(properties::set_properties)
		.service(proxy::proxy_info)
		.service(proxy::set_proxy_links)
		.service(media::upload_icon)
		.service(media::get_icon)
		.service(media::get_banner)
		.service(media::upload_banner)
		.service(media::delete_banner)
		.service(upnp::upnp_status)
		.service(upnp::upnp_network)
		.service(extra_ports::list_extra_ports)
		.service(extra_ports::add_extra_port)
		.service(extra_ports::update_extra_port)
		.service(extra_ports::remove_extra_port)
		.service(geyser::geyser_status)
		.service(geyser::setup_geyser)
		.service(geyser::remove_geyser)
		.service(launch::launch_preview)
		.service(players::list_players)
		.service(players::player_lookup)
		.service(players::list_ip_bans)
		.service(players::ban_ip)
		.service(players::pardon_ip)
		.service(players::player_action);
}
