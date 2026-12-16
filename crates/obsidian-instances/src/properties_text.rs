//! `server.properties` is UTF-8 on current Minecraft versions and Latin-1 on old ones. Files are written as ASCII with
//! `\uXXXX` escapes, which every version reads the same way.

use std::borrow::Cow;
use std::fmt::Write;

const ESCAPE_LEN: usize = 6;

pub fn decode(bytes: &[u8]) -> String {
	let text = match std::str::from_utf8(bytes) {
		Ok(text) => Cow::Borrowed(text),
		Err(_) => Cow::Owned(bytes.iter().map(|&byte| char::from(byte)).collect()),
	};
	join_surrogates(text.trim_start_matches('\u{feff}'))
}

pub fn encode(text: &str) -> String {
	let mut ascii = String::with_capacity(text.len());
	for character in text.chars() {
		if character.is_ascii() {
			ascii.push(character);
			continue;
		}
		for unit in character.encode_utf16(&mut [0; 2]) {
			let _ = write!(ascii, "\\u{unit:04x}");
		}
	}
	ascii
}

/// Java escapes characters such as emoji as two units, which the parser would reject one at a time.
fn join_surrogates(text: &str) -> String {
	let mut joined = String::with_capacity(text.len());
	let mut rest = text;
	while let Some(at) = rest.find('\\') {
		joined.push_str(&rest[..at]);
		rest = &rest[at..];
		let pair = [unit(rest), rest.get(ESCAPE_LEN..).and_then(unit)];
		if let [Some(high), Some(low)] = pair
			&& let Some(Ok(character)) = char::decode_utf16([high, low]).next()
			&& character.len_utf16() == 2
		{
			joined.push(character);
			rest = &rest[ESCAPE_LEN * 2..];
			continue;
		}
		let escaped = rest.chars().nth(1).map_or(1, |next| 1 + next.len_utf8());
		joined.push_str(&rest[..escaped]);
		rest = &rest[escaped..];
	}
	joined.push_str(rest);
	joined
}

fn unit(text: &str) -> Option<u16> {
	let digits = text.strip_prefix("\\u")?.get(..4)?;
	u16::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
	use super::{decode, encode};

	#[test]
	fn utf8_and_latin1_files_read_the_same() {
		assert_eq!(decode("motd=§aHéllo".as_bytes()), "motd=§aHéllo");
		assert_eq!(decode(b"motd=\xa7aH\xe9llo"), "motd=§aHéllo");
	}

	#[test]
	fn surrogate_escapes_become_one_character() {
		assert_eq!(decode(br"motd=\ud83d\ude00 \u00e9"), r"motd=😀 \u00e9");
		assert_eq!(decode(br"motd=C:\\ud83d\ude00"), r"motd=C:\\ud83d\ude00");
		assert_eq!(decode(b"motd=end\\"), "motd=end\\");
	}

	#[test]
	fn encoded_text_is_ascii() {
		assert_eq!(encode("é😀"), r"\u00e9\ud83d\ude00");
	}
}
