//! Where a world spawns its players, read from `level.dat`. Renders start there when nobody is looking at the map.

use std::io::Read;
use std::path::Path;

use fastnbt::Value;
use flate2::read::GzDecoder;

/// The block column of the world spawn, or `None` when `level.dat` is missing, unreadable or does not say.
pub fn spawn_column(server_dir: &Path, level_name: &str) -> Option<(i32, i32)> {
	let file = std::fs::File::open(server_dir.join(level_name).join("level.dat")).ok()?;
	let mut nbt = Vec::new();
	GzDecoder::new(file).read_to_end(&mut nbt).ok()?;
	spawn_from(&fastnbt::from_bytes(&nbt).ok()?)
}

/// 1.21.9 and later keep `spawn.pos`; earlier versions keep `SpawnX` and `SpawnZ`.
fn spawn_from(level: &Value) -> Option<(i32, i32)> {
	let Value::Compound(root) = level else { return None };
	let Value::Compound(data) = root.get("Data")? else { return None };
	if let Some(Value::Compound(spawn)) = data.get("spawn")
		&& let Some(Value::IntArray(position)) = spawn.get("pos")
		&& let [x, _, z] = position[..]
	{
		return Some((x, z));
	}
	match (data.get("SpawnX")?, data.get("SpawnZ")?) {
		(Value::Int(x), Value::Int(z)) => Some((*x, *z)),
		_ => None,
	}
}

#[cfg(test)]
mod tests {
	use std::collections::HashMap;

	use fastnbt::IntArray;

	use super::*;

	fn level(data: HashMap<String, Value>) -> Value {
		Value::Compound(HashMap::from([("Data".to_owned(), Value::Compound(data))]))
	}

	#[test]
	fn reads_the_spawn_of_older_and_newer_worlds() {
		let older = level(HashMap::from([("SpawnX".to_owned(), Value::Int(-40)), ("SpawnZ".to_owned(), Value::Int(900))]));
		assert_eq!(spawn_from(&older), Some((-40, 900)));
		let spawn = HashMap::from([("pos".to_owned(), Value::IntArray(IntArray::new(vec![12, 70, -8])))]);
		let newer = level(HashMap::from([("spawn".to_owned(), Value::Compound(spawn))]));
		assert_eq!(spawn_from(&newer), Some((12, -8)));
		assert_eq!(spawn_from(&level(HashMap::new())), None);
	}
}
