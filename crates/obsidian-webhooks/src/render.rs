use minijinja::{AutoEscape, Environment, Value};
use obsidian_common::{CommonError, Result};

use crate::model::{MAX_TEMPLATE_CHARS, WebhookEvent};
use crate::notice::{Context, Notice};

/// Enough for loops over crash hints, small enough that a template cannot keep a worker busy.
const FUEL: u64 = 20_000;
pub const MAX_MESSAGE_CHARS: usize = 3500;

fn environment() -> Environment<'static> {
	let mut env = Environment::new();
	env.set_fuel(Some(FUEL));
	env.set_auto_escape_callback(|_| AutoEscape::None);
	env.set_keep_trailing_newline(false);
	env
}

pub fn render(template: &str, context: &Context) -> Result<String> {
	let rendered = environment()
		.render_str(template, Value::from_serialize(context))
		.map_err(|error| CommonError::Invalid(format!("the template has an error: {error}")))?;
	Ok(clip(rendered.trim()))
}

pub fn template_for(custom: Option<&String>, event: WebhookEvent) -> &str {
	custom.map_or(event.default_template(), String::as_str)
}

/// Compiles the template and renders it with sample values, so mistakes show up when it is saved rather than when it is sent.
pub fn validate(event: WebhookEvent, template: &str) -> Result<()> {
	if template.chars().count() > MAX_TEMPLATE_CHARS {
		return Err(CommonError::Invalid(format!(
			"the {} template is longer than {MAX_TEMPLATE_CHARS} characters",
			event.label().to_lowercase()
		)));
	}
	let context = Context::new(&Notice::sample(0, event), "Survival", Some("https://panel.example.com"));
	render(template, &context)
		.map_err(|error| CommonError::Invalid(format!("{}: {error}", event.label())))
		.map(drop)
}

fn clip(text: &str) -> String {
	match text.char_indices().nth(MAX_MESSAGE_CHARS) {
		Some((cut, _)) => format!("{}…", &text[..cut]),
		None => text.to_owned(),
	}
}

#[cfg(test)]
mod tests {
	use strum::IntoEnumIterator;

	use super::{MAX_MESSAGE_CHARS, render, validate};
	use crate::model::WebhookEvent;
	use crate::notice::{Context, Detail, Notice};

	#[test]
	fn every_default_template_renders() {
		for event in WebhookEvent::iter() {
			validate(event, event.default_template()).expect("default template is valid");
		}
	}

	#[test]
	fn templates_fill_in_event_values() {
		let notice = Notice::new(3, WebhookEvent::BackupFinished, Detail::Backup {
			label: "nightly".into(),
			size_bytes: 2048,
			files: 12,
		});
		let context = Context::new(&notice, "Creative", Some("https://panel.example.com/"));
		let message = render(WebhookEvent::BackupFinished.default_template(), &context).expect("renders");
		assert_eq!(message, "Backup of **Creative** finished: 12 files, 2.0 KiB.");
		let link = render("{{ url }}", &context).expect("renders");
		assert_eq!(link, "https://panel.example.com/instances/3");
	}

	#[test]
	fn crash_hints_render_as_a_list_and_missing_values_as_nothing() {
		let notice = Notice::new(1, WebhookEvent::ServerCrashed, Detail::Crash { hints: vec!["a".into(), "b".into()] });
		let context = Context::new(&notice, "S", None);
		assert_eq!(render(WebhookEvent::ServerCrashed.default_template(), &context).expect("renders"), "**S** crashed.\n- a\n- b");
		assert_eq!(render("[{{ player }}][{{ url }}]", &context).expect("renders"), "[][]");
	}

	#[test]
	fn broken_and_runaway_templates_are_refused() {
		assert!(validate(WebhookEvent::ServerStarted, "{{ server").is_err());
		assert!(validate(WebhookEvent::ServerStarted, "{% for i in range(100000) %}{% for j in range(100000) %}x{% endfor %}{% endfor %}").is_err());
		assert!(validate(WebhookEvent::ServerStarted, &"x".repeat(5000)).is_err());
	}

	#[test]
	fn long_messages_are_clipped() {
		let context = Context::new(&Notice::sample(1, WebhookEvent::ServerStarted), "S", None);
		let message = render("{{ 'x' * 5000 }}", &context).expect("renders");
		assert_eq!(message.chars().count(), MAX_MESSAGE_CHARS + 1);
	}
}
