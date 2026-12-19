use obsidian_common::{InstanceId, Result};

use crate::args;
use crate::install::load_launch;
use crate::manager::InstanceManager;

impl InstanceManager {
	pub async fn launch_preview(
		&self,
		id: InstanceId,
		jvm_args: &str,
		minecraft_args: &str,
		memory_min_mb: u32,
		memory_max_mb: u32,
	) -> Result<String> {
		args::validate(jvm_args, minecraft_args)?;
		let instance = self.get(id).await?;
		let java = match self.resolve_java(&instance).await {
			Ok(runtime) => runtime.path.to_string_lossy().into_owned(),
			Err(_) => "java".to_owned(),
		};
		let mut command = vec![java, format!("-Xms{memory_min_mb}M"), format!("-Xmx{memory_max_mb}M")];
		command.extend(args::parse(jvm_args)?);
		command.extend(load_launch(&instance.directory).await.unwrap_or_default());
		command.extend(args::parse(minecraft_args)?);
		Ok(args::display(&command))
	}
}
