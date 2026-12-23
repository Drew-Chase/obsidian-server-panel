use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

use encoding_rs::UTF_8;
use java_properties::{PropertiesError, PropertiesIter, PropertiesWriter};
use obsidian_common::{CommonError, InstanceId, Result};

use crate::bedrock;
use crate::manager::InstanceManager;
use crate::model::UpdateInstance;
use crate::properties_text;

const FILE: &str = "server.properties";
const PORT_KEY: &str = "server-port";
const HEADER: &str = "Minecraft server properties";

fn invalid(error: PropertiesError) -> CommonError {
	CommonError::Other(format!("server.properties: {error}"))
}

pub async fn read(dir: &Path) -> Result<BTreeMap<String, String>> {
	let bytes = match tokio::fs::read(dir.join(FILE)).await {
		Ok(bytes) => bytes,
		Err(error) if error.kind() == ErrorKind::NotFound => return Ok(BTreeMap::new()),
		Err(error) => return Err(error.into()),
	};
	parse(&bytes)
}

pub(crate) fn parse(bytes: &[u8]) -> Result<BTreeMap<String, String>> {
	let text = properties_text::decode(bytes);
	let mut properties = BTreeMap::new();
	PropertiesIter::new_with_encoding(text.as_bytes(), UTF_8)
		.read_into(|key, value| {
			properties.insert(key, value);
		})
		.map_err(invalid)?;
	Ok(properties)
}

pub async fn write(dir: &Path, properties: &BTreeMap<String, String>) -> Result<()> {
	tokio::fs::write(dir.join(FILE), render(properties)?).await?;
	Ok(())
}

fn render(properties: &BTreeMap<String, String>) -> Result<String> {
	let mut buffer = Vec::new();
	let mut writer = PropertiesWriter::new_with_encoding(&mut buffer, UTF_8);
	writer.write_comment(HEADER).map_err(invalid)?;
	for (key, value) in properties {
		writer.write(key, value).map_err(invalid)?;
	}
	writer.finish().map_err(invalid)?;
	drop(writer);
	let text = String::from_utf8(buffer).map_err(|error| CommonError::Other(error.to_string()))?;
	Ok(properties_text::encode(&text))
}

pub(crate) async fn sync_port(dir: &Path, port: u16) -> Result<()> {
	let mut properties = read(dir).await?;
	properties.insert(PORT_KEY.to_owned(), port.to_string());
	write(dir, &properties).await
}

impl InstanceManager {
	pub async fn properties(&self, id: InstanceId) -> Result<BTreeMap<String, String>> {
		let instance = self.get(id).await?;
		if instance.loader.is_bedrock() {
			return bedrock::properties::read(&instance.directory).await;
		}
		read(&instance.directory).await
	}

	pub async fn set_properties(&self, id: InstanceId, mut properties: BTreeMap<String, String>) -> Result<()> {
		let instance = self.get(id).await?;
		if instance.loader.is_proxy() {
			return Err(CommonError::Invalid("a proxy has no server.properties; edit its own config file instead".into()));
		}
		if instance.loader.is_bedrock() {
			return self.set_bedrock_properties(id, properties).await;
		}
		let requested_port = properties.get(PORT_KEY).and_then(|value| value.trim().parse::<u16>().ok());
		if let Some(port) = requested_port.filter(|port| *port != instance.port) {
			self.update(id, UpdateInstance { port: Some(port), ..Default::default() }).await?;
		}
		let instance = self.get(id).await?;
		let stored = read(&instance.directory).await?;
		crate::rcon_config::keep_stored(&mut properties, &stored);
		self.pin_link_properties(id, &mut properties).await?;
		properties.insert(PORT_KEY.to_owned(), instance.port.to_string());
		write(&instance.directory, &properties).await
	}
}

#[cfg(test)]
mod tests {
	use super::{parse, render};

	#[test]
	fn values_survive_a_load_and_save() {
		for file in ["motd=§aHéllo 日本 😀\n".as_bytes(), b"motd=\\u00a7aH\\u00e9llo \\u65e5\\u672c \\ud83d\\ude00\n"] {
			let first = parse(file).expect("first read");
			assert_eq!(first["motd"], "§aHéllo 日本 😀");
			let saved = render(&first).expect("save");
			assert!(saved.is_ascii(), "old versions read the file as Latin-1: {saved}");
			assert_eq!(parse(saved.as_bytes()).expect("second read"), first);
		}
	}

	#[test]
	fn latin1_files_from_old_versions_are_read() {
		assert_eq!(parse(b"motd=caf\xe9\n").expect("read")["motd"], "café");
	}
}
