use obsidian_common::{InstanceId, Result};
use obsidian_java::JavaSource;

use crate::args;
use crate::install::load_launch;
use crate::manager::InstanceManager;
use crate::model::Instance;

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
		if instance.loader.is_bedrock() {
			let launch = load_launch(&instance.directory).await.unwrap_or_default();
			let program = launch.program.unwrap_or_else(|| obsidian_loaders::bedrock_program().to_owned());
			let mut command = vec![instance.directory.join(program).to_string_lossy().into_owned()];
			command.extend(launch.args);
			return Ok(args::display(&command));
		}
		let java = self.installed_java(&instance).await.unwrap_or_else(|| "java".to_owned());
		let mut command = vec![java, format!("-Xms{memory_min_mb}M"), format!("-Xmx{memory_max_mb}M")];
		command.extend(self.timezone_flag());
		command.extend(args::parse(jvm_args)?);
		command.extend(self.geyser_jvm_flag(id).await);
		command.extend(self.tmpdir_flag(id));
		command.extend(load_launch(&instance.directory).await.unwrap_or_default().args);
		command.extend(args::parse(minecraft_args)?);
		Ok(args::display(&command))
	}

	/// Unlike `resolve_java`, this never downloads a runtime: a preview must not start an install.
	async fn installed_java(&self, instance: &Instance) -> Option<String> {
		let runtimes = self.java.list().await.ok()?;
		let runtime = match instance.java_runtime_id {
			Some(id) => runtimes.into_iter().find(|runtime| runtime.id == id),
			None => {
				let component = match self.java_component(instance.id).await.ok()? {
					Some(component) => component,
					None => self.java.requirement_for(instance.loader, &instance.mc_version).await.ok()?.component,
				};
				runtimes
					.into_iter()
					.find(|runtime| runtime.source == JavaSource::Piston && runtime.component.as_deref() == Some(component.as_str()))
			}
		}?;
		Some(runtime.path.to_string_lossy().into_owned())
	}
}
