use obsidian_common::{CommonError, Result};

pub fn parse(text: &str) -> Result<Vec<String>> {
	shlex::split(text).ok_or_else(|| CommonError::Invalid("arguments have an unclosed quote or a trailing backslash".into()))
}

/// Arguments saved before quoting existed may hold a stray quote, so launching never fails on them.
/// Migration 0021 doubled their backslashes, which this undoes to keep their old meaning.
pub fn parse_lenient(text: &str) -> Vec<String> {
	parse(text).unwrap_or_else(|_| text.split_whitespace().map(|word| word.replace("\\\\", "\\")).collect())
}

pub fn validate(jvm_args: &str, minecraft_args: &str) -> Result<()> {
	parse(jvm_args).map_err(|_| CommonError::Invalid("JVM arguments have an unclosed quote or a trailing backslash".into()))?;
	parse(minecraft_args)
		.map_err(|_| CommonError::Invalid("Minecraft arguments have an unclosed quote or a trailing backslash".into()))?;
	Ok(())
}

pub fn display(args: &[String]) -> String {
	shlex::try_join(args.iter().map(String::as_str)).unwrap_or_else(|_| args.join(" "))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn splits_on_whitespace_and_honours_quotes() {
		assert_eq!(parse("-Xss1M  -Dname=\"My Server\" 'a b'").unwrap(), ["-Xss1M", "-Dname=My Server", "a b"]);
		assert_eq!(parse("-Da=b\\ c\n--nogui").unwrap(), ["-Da=b c", "--nogui"]);
		assert!(parse("").unwrap().is_empty());
	}

	#[test]
	fn rejects_unclosed_quotes() {
		assert!(parse("-Dname=\"oops").is_err());
		assert!(validate("-Xss1M", "--world 'x").is_err());
		assert!(validate("-Dok=\"a b\"", "--nogui").is_ok());
	}

	#[test]
	fn lenient_falls_back_to_whitespace() {
		assert_eq!(parse_lenient("-Dname=\"oops x"), ["-Dname=\"oops", "x"]);
		assert_eq!(parse_lenient("-Dd=C:\\\\tmp \"x"), ["-Dd=C:\\tmp", "\"x"]);
		assert_eq!(parse_lenient("-Dd=C:\\\\tmp"), ["-Dd=C:\\tmp"]);
	}

	#[test]
	fn display_quotes_only_when_needed() {
		let args = vec!["java".to_owned(), "-Dname=My Server".to_owned(), "-jar".to_owned()];
		assert_eq!(display(&args), "java '-Dname=My Server' -jar");
	}
}
