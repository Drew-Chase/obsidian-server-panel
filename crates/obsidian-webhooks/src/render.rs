use std::io::{self, Write};

use minijinja::machinery::{Token, WhitespaceConfig, tokenize};
use minijinja::{AutoEscape, Environment, Error, Value, filters, tests as checks};
use obsidian_common::{CommonError, Result};

use crate::model::{MAX_TEMPLATE_CHARS, WebhookEvent};
use crate::notice::{Context, Notice};

/// Enough for loops over crash hints, small enough that a template cannot keep a worker busy.
const FUEL: u64 = 20_000;
pub const MAX_MESSAGE_CHARS: usize = 3500;
const MAX_OUTPUT_BYTES: usize = MAX_MESSAGE_CHARS * 4 + 4;
/// Fuel counts instructions, not memory: with these a few instructions could double a string until the panel runs out of memory.
const GROWING_OPERATORS: [&str; 4] = ["~", "+", "*", "**"];
const ALLOWED_BLOCKS: [&str; 8] = ["if", "elif", "else", "endif", "for", "endfor", "raw", "endraw"];

/// Only filters whose output is no larger than a few times their input, and no capturing blocks, so a template's memory stays bounded.
fn environment() -> Environment<'static> {
	let mut env = Environment::empty();
	env.set_fuel(Some(FUEL));
	env.set_auto_escape_callback(|_| AutoEscape::None);
	env.set_keep_trailing_newline(false);
	env.add_filter("upper", filters::upper);
	env.add_filter("lower", filters::lower);
	env.add_filter("title", filters::title);
	env.add_filter("capitalize", filters::capitalize);
	env.add_filter("trim", filters::trim);
	env.add_filter("default", filters::default);
	env.add_filter("d", filters::default);
	env.add_filter("length", filters::length);
	env.add_filter("count", filters::length);
	env.add_filter("first", filters::first);
	env.add_filter("last", filters::last);
	env.add_filter("reverse", filters::reverse);
	env.add_filter("string", filters::string);
	env.add_filter("int", filters::int);
	env.add_filter("round", filters::round);
	env.add_filter("abs", filters::abs);
	env.add_filter("join", join);
	env.add_test("defined", checks::is_defined);
	env.add_test("undefined", checks::is_undefined);
	env.add_test("none", checks::is_none);
	env
}

fn join(value: &Value, separator: Option<&str>) -> std::result::Result<String, Error> {
	let separator = separator.unwrap_or_default();
	let mut joined = String::new();
	for (index, item) in value.try_iter()?.enumerate() {
		if joined.len() > MAX_OUTPUT_BYTES {
			break;
		}
		if index > 0 {
			joined.push_str(separator);
		}
		match item.as_str() {
			Some(text) => joined.push_str(text),
			None => joined.push_str(&item.to_string()),
		}
	}
	Ok(clip(&joined))
}

fn check_syntax(template: &str) -> Result<()> {
	let mut after_block_start = false;
	let mut in_block = false;
	for token in tokenize(template, false, Default::default(), WhitespaceConfig::default()) {
		let (token, _) = token.map_err(|error| CommonError::Invalid(format!("the template has an error: {error}")))?;
		let refused = match &token {
			Token::Tilde => Some("~"),
			Token::Plus => Some("+"),
			Token::Mul => Some("*"),
			Token::Pow => Some("**"),
			Token::Ident(word) if after_block_start && !ALLOWED_BLOCKS.contains(word) => Some(*word),
			Token::Ident(word) if in_block && *word == "recursive" => Some(*word),
			_ => None,
		};
		match token {
			Token::BlockStart => in_block = true,
			Token::BlockEnd => in_block = false,
			_ => {}
		}
		if let Some(refused) = refused {
			let what = if GROWING_OPERATORS.contains(&refused) { "the operator" } else { "the tag" };
			return Err(CommonError::Invalid(format!(
				"the template uses {what} `{refused}`, which webhooks do not support; use if and for tags, values and filters"
			)));
		}
		after_block_start = matches!(token, Token::BlockStart);
	}
	Ok(())
}

/// Stops taking output once a message is long enough, so a loop cannot build a huge message before it is clipped.
struct Capped {
	bytes: Vec<u8>,
	full: bool,
}

impl Write for Capped {
	fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
		if self.bytes.len() + buf.len() > MAX_OUTPUT_BYTES {
			self.full = true;
			return Err(io::Error::other("message too long"));
		}
		self.bytes.extend_from_slice(buf);
		Ok(buf.len())
	}

	fn flush(&mut self) -> io::Result<()> {
		Ok(())
	}
}

pub fn render(template: &str, context: &Context) -> Result<String> {
	check_syntax(template)?;
	let invalid = |error: Error| CommonError::Invalid(format!("the template has an error: {error}"));
	let env = environment();
	let compiled = env.template_from_str(template).map_err(invalid)?;
	let mut output = Capped { bytes: Vec::new(), full: false };
	if let Err(error) = compiled.render_captured_to(context, &mut output)
		&& !output.full
	{
		return Err(invalid(error));
	}
	Ok(clip(String::from_utf8_lossy(&output.bytes).trim()))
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
		let ten = "[1, 1, 1, 1, 1, 1, 1, 1, 1, 1]";
		let nested = format!(
			"{{% for a in {ten} %}}{{% for b in {ten} %}}{{% for c in {ten} %}}{{% for d in {ten} %}}{{% for e in {ten} %}}x\
			{{% endfor %}}{{% endfor %}}{{% endfor %}}{{% endfor %}}{{% endfor %}}"
		);
		assert!(validate(WebhookEvent::ServerStarted, &nested).is_err());
		assert!(validate(WebhookEvent::ServerStarted, &"x".repeat(5000)).is_err());
	}

	#[test]
	fn templates_cannot_grow_values() {
		for template in [
			"{{ server ~ server }}",
			"{{ 'x' * 100000000 }}",
			"{{ server + server }}",
			"{% set a = server %}{{ a }}",
			"{% macro m() %}x{% endmacro %}{{ m() }}",
			"{% filter upper %}x{% endfilter %}",
			"{% for h in hints recursive %}{{ loop(h) }}{% endfor %}",
			"{{ server|replace('', 'xxxx') }}",
			"{{ range(10)|join }}",
		] {
			assert!(validate(WebhookEvent::ServerCrashed, template).is_err(), "{template} should be refused");
		}
	}

	#[test]
	fn markdown_filters_and_tests_still_work() {
		let notice = Notice::new(1, WebhookEvent::ServerCrashed, Detail::Crash { hints: vec!["a".into(), "b".into()] });
		let context = Context::new(&notice, "Survival", None);
		let template = "**{{ server|upper }}** *crashed* {{ hints|join(', ') }}{% if player is undefined %}.{% endif %}";
		assert_eq!(render(template, &context).expect("renders"), "**SURVIVAL** *crashed* a, b.");
	}

	#[test]
	fn long_messages_are_clipped() {
		let context = Context::new(&Notice::sample(1, WebhookEvent::ServerStarted), "S", None);
		let ten = "[1, 1, 1, 1, 1, 1, 1, 1, 1, 1]";
		let line = "x".repeat(50);
		let clipped = format!("{{% for a in {ten} %}}{{% for b in {ten} %}}{line}{{% endfor %}}{{% endfor %}}");
		assert_eq!(render(&clipped, &context).expect("renders").chars().count(), MAX_MESSAGE_CHARS + 1);
		let capped = format!("{{% for a in {ten} %}}{{% for b in {ten} %}}{{% for c in {ten} %}}{line}{{% endfor %}}{{% endfor %}}{{% endfor %}}");
		assert_eq!(render(&capped, &context).expect("renders").chars().count(), MAX_MESSAGE_CHARS + 1);
	}
}
