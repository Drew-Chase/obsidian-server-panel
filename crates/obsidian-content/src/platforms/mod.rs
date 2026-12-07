mod curseforge;
mod hangar;
mod modrinth;
mod spiget;

pub use curseforge::CurseForge;
pub use hangar::Hangar;
pub use modrinth::Modrinth;
pub use spiget::Spiget;

fn is_server_pack_name(name: &str) -> bool {
	let lower = name.to_ascii_lowercase();
	lower.contains("server") && (lower.ends_with(".zip") || lower.ends_with(".mrpack"))
}
