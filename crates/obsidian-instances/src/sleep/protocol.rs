//! The few Java Edition packets a sleeping server needs: the handshake, the status exchange, the start of a login and its
//! refusal, plus the pre-1.7 status ping. Full protocol crates track every packet of every version, which this never
//! reads.

use std::io::{self, ErrorKind};

use tokio::io::{AsyncRead, AsyncReadExt};

pub(crate) const LEGACY_PING: u8 = 0xFE;
const LEGACY_KICK: u8 = 0xFF;
const LEGACY_PROTOCOL: u32 = 127;
const MAX_PACKET: usize = 2048;
const MAX_ADDRESS_CHARS: usize = 255;
const MAX_NAME_CHARS: usize = 16;
const HANDSHAKE: i32 = 0x00;
const STATUS_REQUEST: i32 = 0x00;
const STATUS_RESPONSE: i32 = 0x00;
const LOGIN_START: i32 = 0x00;
const LOGIN_DISCONNECT: i32 = 0x00;
pub(crate) const PING: i32 = 0x01;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Intent {
	Status,
	Login,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Handshake {
	pub protocol: i32,
	pub intent: Intent,
}

pub(crate) struct Packet {
	pub id: i32,
	pub payload: Vec<u8>,
}

fn invalid(message: &str) -> io::Error {
	io::Error::new(ErrorKind::InvalidData, message.to_owned())
}

fn accumulate(value: &mut u32, index: u32, byte: u8) -> io::Result<bool> {
	if index == 5 {
		return Err(invalid("a VarInt is longer than five bytes"));
	}
	*value |= u32::from(byte & 0x7F) << (7 * index);
	Ok(byte & 0x80 == 0)
}

/// Reads a VarInt whose first byte was already taken off the stream.
async fn read_varint_after<R: AsyncRead + Unpin>(first: u8, reader: &mut R) -> io::Result<i32> {
	let mut value = 0u32;
	let mut byte = first;
	let mut index = 0;
	while !accumulate(&mut value, index, byte)? {
		index += 1;
		byte = reader.read_u8().await?;
	}
	Ok(value as i32)
}

fn take_varint(buffer: &mut &[u8]) -> io::Result<i32> {
	let mut value = 0u32;
	for index in 0.. {
		let (&byte, rest) = buffer.split_first().ok_or_else(|| invalid("a packet ends inside a VarInt"))?;
		*buffer = rest;
		if accumulate(&mut value, index, byte)? {
			break;
		}
	}
	Ok(value as i32)
}

fn take_string(buffer: &mut &[u8], max_chars: usize) -> io::Result<String> {
	let length = usize::try_from(take_varint(buffer)?).map_err(|_| invalid("a string has a negative length"))?;
	if length > max_chars * 4 || length > buffer.len() {
		return Err(invalid("a string is longer than allowed"));
	}
	let (bytes, rest) = buffer.split_at(length);
	*buffer = rest;
	let text = std::str::from_utf8(bytes).map_err(|_| invalid("a string is not UTF-8"))?;
	if text.chars().count() > max_chars {
		return Err(invalid("a string is longer than allowed"));
	}
	Ok(text.to_owned())
}

/// Reads one uncompressed packet. `first` is the first byte of its length when the caller already read it.
pub(crate) async fn read_packet<R: AsyncRead + Unpin>(first: Option<u8>, reader: &mut R) -> io::Result<Packet> {
	let first = match first {
		Some(byte) => byte,
		None => reader.read_u8().await?,
	};
	let length = read_varint_after(first, reader).await?;
	let length = usize::try_from(length).map_err(|_| invalid("a packet has a negative length"))?;
	if length == 0 || length > MAX_PACKET {
		return Err(invalid("a packet has an unexpected length"));
	}
	let mut body = vec![0; length];
	reader.read_exact(&mut body).await?;
	let mut cursor = body.as_slice();
	let id = take_varint(&mut cursor)?;
	let payload = cursor.to_vec();
	Ok(Packet { id, payload })
}

pub(crate) fn handshake(packet: &Packet) -> io::Result<Handshake> {
	if packet.id != HANDSHAKE {
		return Err(invalid("the first packet is not a handshake"));
	}
	let mut cursor = packet.payload.as_slice();
	let protocol = take_varint(&mut cursor)?;
	take_string(&mut cursor, MAX_ADDRESS_CHARS)?;
	if cursor.len() < 2 {
		return Err(invalid("the handshake has no port"));
	}
	cursor = &cursor[2..];
	let intent = match take_varint(&mut cursor)? {
		1 => Intent::Status,
		2 | 3 => Intent::Login,
		_ => return Err(invalid("the handshake asks for an unknown state")),
	};
	Ok(Handshake { protocol, intent })
}

pub(crate) fn is_status_request(packet: &Packet) -> bool {
	packet.id == STATUS_REQUEST
}

/// The player name of a Login Start packet. Newer versions add a UUID after it, which is not needed.
pub(crate) fn login_name(packet: &Packet) -> io::Result<String> {
	if packet.id != LOGIN_START {
		return Err(invalid("the login does not start with Login Start"));
	}
	take_string(&mut packet.payload.as_slice(), MAX_NAME_CHARS)
}

fn put_varint(out: &mut Vec<u8>, value: i32) {
	let mut value = value as u32;
	loop {
		let byte = (value & 0x7F) as u8;
		value >>= 7;
		if value == 0 {
			out.push(byte);
			return;
		}
		out.push(byte | 0x80);
	}
}

fn put_string(out: &mut Vec<u8>, text: &str) {
	put_varint(out, text.len() as i32);
	out.extend_from_slice(text.as_bytes());
}

fn frame(id: i32, payload: &[u8]) -> Vec<u8> {
	let mut body = Vec::with_capacity(payload.len() + 5);
	put_varint(&mut body, id);
	body.extend_from_slice(payload);
	let mut packet = Vec::with_capacity(body.len() + 5);
	put_varint(&mut packet, body.len() as i32);
	packet.extend(body);
	packet
}

pub(crate) fn status_response(json: &str) -> Vec<u8> {
	let mut payload = Vec::with_capacity(json.len() + 5);
	put_string(&mut payload, json);
	frame(STATUS_RESPONSE, &payload)
}

pub(crate) fn pong(payload: &[u8]) -> Vec<u8> {
	frame(PING, payload)
}

/// Login Disconnect. Its reason stays a JSON text component in every version, unlike the play-state kick.
pub(crate) fn login_disconnect(reason_json: &str) -> Vec<u8> {
	let mut payload = Vec::with_capacity(reason_json.len() + 5);
	put_string(&mut payload, reason_json);
	frame(LOGIN_DISCONNECT, &payload)
}

/// The kick packet that answers a 1.4–1.6 server list ping, which these clients parse as a status line.
pub(crate) fn legacy_status(version: &str, motd: &str, max_players: u32) -> Vec<u8> {
	let text = format!("\u{a7}1\0{LEGACY_PROTOCOL}\0{version}\0{motd}\00\0{max_players}");
	let units: Vec<u16> = text.encode_utf16().collect();
	let mut packet = Vec::with_capacity(3 + units.len() * 2);
	packet.push(LEGACY_KICK);
	packet.extend_from_slice(&(units.len() as u16).to_be_bytes());
	packet.extend(units.iter().flat_map(|unit| unit.to_be_bytes()));
	packet
}

#[cfg(test)]
pub(crate) mod tests {
	use super::*;

	pub(crate) fn handshake_packet(protocol: i32, next: i32) -> Vec<u8> {
		let mut payload = Vec::new();
		put_varint(&mut payload, protocol);
		put_string(&mut payload, "play.example.com");
		payload.extend_from_slice(&25565u16.to_be_bytes());
		put_varint(&mut payload, next);
		frame(HANDSHAKE, &payload)
	}

	pub(crate) fn login_start(name: &str) -> Vec<u8> {
		let mut payload = Vec::new();
		put_string(&mut payload, name);
		payload.extend_from_slice(&[0x11; 16]);
		frame(LOGIN_START, &payload)
	}

	async fn read(bytes: &[u8]) -> io::Result<Packet> {
		let mut reader = bytes;
		read_packet(None, &mut reader).await
	}

	#[tokio::test]
	async fn varints_survive_a_round_trip() {
		for value in [0, 1, 127, 128, 255, 25565, 2_097_151, i32::MAX, -1, i32::MIN] {
			let mut bytes = Vec::new();
			put_varint(&mut bytes, value);
			let mut reader = &bytes[1..];
			assert_eq!(read_varint_after(bytes[0], &mut reader).await.unwrap(), value, "{value}");
			assert_eq!(take_varint(&mut bytes.as_slice()).unwrap(), value, "{value}");
		}
	}

	#[tokio::test]
	async fn a_varint_longer_than_five_bytes_is_refused() {
		let mut reader: &[u8] = &[0x80, 0x80, 0x80, 0x80, 0x01];
		assert!(read_varint_after(0x80, &mut reader).await.is_err());
	}

	#[tokio::test]
	async fn handshakes_name_their_intent() {
		let status = read(&handshake_packet(769, 1)).await.unwrap();
		assert_eq!(handshake(&status).unwrap(), Handshake { protocol: 769, intent: Intent::Status });
		let transfer = read(&handshake_packet(769, 3)).await.unwrap();
		assert_eq!(handshake(&transfer).unwrap().intent, Intent::Login);
		let unknown = read(&handshake_packet(769, 9)).await.unwrap();
		assert!(handshake(&unknown).is_err());
	}

	#[tokio::test]
	async fn oversized_packets_are_refused_before_reading_them() {
		let mut bytes = Vec::new();
		put_varint(&mut bytes, (MAX_PACKET + 1) as i32);
		assert!(read(&bytes).await.is_err());
	}

	#[tokio::test]
	async fn login_names_are_read_and_bounded() {
		let packet = read(&login_start("Steve")).await.unwrap();
		assert_eq!(login_name(&packet).unwrap(), "Steve");
		let long = read(&login_start("abcdefghijklmnopq")).await.unwrap();
		assert!(login_name(&long).is_err());
	}

	#[test]
	fn the_legacy_reply_carries_every_field() {
		let packet = legacy_status("1.21.4", "Sleeping", 20);
		assert_eq!(packet[0], LEGACY_KICK);
		let units: Vec<u16> = packet[3..].chunks(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
		assert_eq!(usize::from(u16::from_be_bytes([packet[1], packet[2]])), units.len());
		let text = String::from_utf16(&units).unwrap();
		assert_eq!(text.split('\0').collect::<Vec<_>>(), ["\u{a7}1", "127", "1.21.4", "Sleeping", "0", "20"]);
	}
}
