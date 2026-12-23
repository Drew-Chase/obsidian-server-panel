//! Named banners, which the game's own maps mark, read from a chunk's block entities.

use fastnbt::Value;
use serde::Serialize;

use super::raw::RawBlockEntity;

const NAME_LIMIT: usize = 64;

/// A banner a player named, at absolute block coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Banner {
	pub x: i32,
	pub y: i32,
	pub z: i32,
	pub name: String,
	/// The dye colour, such as `light_blue`.
	pub color: String,
}

/// The banner a block entity describes, or `None` when it is another block or has no name. `block` is the block at its
/// position, which carries the colour.
pub(super) fn named_banner(entity: &RawBlockEntity, block: Option<&str>) -> Option<Banner> {
	if entity.id.trim_start_matches("minecraft:") != "banner" && !entity.id.eq_ignore_ascii_case("Banner") {
		return None;
	}
	let name: String = plain_text(entity.custom_name.as_ref()?).trim().chars().take(NAME_LIMIT).collect();
	if name.is_empty() {
		return None;
	}
	Some(Banner {
		x: entity.x,
		y: entity.y,
		z: entity.z,
		name,
		color: block.and_then(banner_colour).unwrap_or("white").to_owned(),
	})
}

fn banner_colour(block: &str) -> Option<&str> {
	let name = block.rsplit(':').next()?;
	name.strip_suffix("_wall_banner").or_else(|| name.strip_suffix("_banner"))
}

/// A custom name without its formatting. Names are a plain string before 1.13, a JSON text component in a string up to 1.21.4,
/// and a text component in NBT from 1.21.5.
fn plain_text(name: &Value) -> String {
	match name {
		Value::String(text) => match serde_json::from_str::<serde_json::Value>(text) {
			Ok(json) if !json.is_number() && !json.is_boolean() && !json.is_null() => json_text(&json),
			_ => text.clone(),
		},
		Value::Compound(fields) => {
			let own = fields.get("text").or_else(|| fields.get("translate")).or_else(|| fields.get("")).map(plain_component).unwrap_or_default();
			let extra = fields.get("extra").map(plain_component).unwrap_or_default();
			own + &extra
		}
		Value::List(parts) => parts.iter().map(plain_component).collect(),
		_ => String::new(),
	}
}

/// A component nested inside another one, where a string is always literal text.
fn plain_component(value: &Value) -> String {
	match value {
		Value::String(text) => text.clone(),
		other => plain_text(other),
	}
}

fn json_text(json: &serde_json::Value) -> String {
	match json {
		serde_json::Value::String(text) => text.clone(),
		serde_json::Value::Array(parts) => parts.iter().map(json_text).collect(),
		serde_json::Value::Object(fields) => {
			let own = fields.get("text").or_else(|| fields.get("translate")).map(json_text).unwrap_or_default();
			let extra = fields.get("extra").map(json_text).unwrap_or_default();
			own + &extra
		}
		_ => String::new(),
	}
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use super::*;

	fn entity(id: &str, name: Option<Value>) -> RawBlockEntity {
		RawBlockEntity {
			id: id.to_owned(),
			x: 10,
			y: 64,
			z: -3,
			custom_name: name,
		}
	}

	fn named(name: Value) -> Option<Banner> {
		named_banner(&entity("minecraft:banner", Some(name)), Some("minecraft:red_banner"))
	}

	#[test]
	fn reads_a_plain_name_from_before_text_components() {
		assert_eq!(named(Value::String("Home Base".into())).unwrap().name, "Home Base");
	}

	#[test]
	fn reads_a_json_name_and_drops_its_formatting() {
		let name = r#"{"text":"Farm ","color":"green","extra":[{"text":"North","bold":true},"!"]}"#;
		assert_eq!(named(Value::String(name.into())).unwrap().name, "Farm North!");
		assert_eq!(named(Value::String(r#""Quoted""#.into())).unwrap().name, "Quoted");
	}

	#[test]
	fn reads_a_name_stored_as_nbt() {
		let extra = Value::List(vec![Value::Compound(HashMap::from([("text".to_owned(), Value::String("Hub".into()))]))]);
		let name = Value::Compound(HashMap::from([("text".to_owned(), Value::String("Nether ".into())), ("extra".to_owned(), extra)]));
		assert_eq!(named(name).unwrap().name, "Nether Hub");
	}

	#[test]
	fn a_name_that_looks_like_a_number_stays_text() {
		assert_eq!(named(Value::String("42".into())).unwrap().name, "42");
	}

	#[test]
	fn takes_the_colour_from_the_block() {
		let wall = named_banner(&entity("minecraft:banner", Some(Value::String("A".into()))), Some("minecraft:light_blue_wall_banner"));
		assert_eq!(wall.unwrap().color, "light_blue");
		assert_eq!(named(Value::String("A".into())).unwrap().color, "red");
	}

	#[test]
	fn skips_unnamed_banners_and_other_blocks() {
		assert!(named_banner(&entity("minecraft:banner", None), Some("minecraft:red_banner")).is_none());
		assert!(named(Value::String("  ".into())).is_none());
		assert!(named_banner(&entity("minecraft:chest", Some(Value::String("Loot".into()))), Some("minecraft:chest")).is_none());
	}
}
