//! The handshake and the few packets the router answers itself. A full protocol crate tracks every
//! packet of every version; the router only needs these, which have not changed since 1.7.

use std::io::{self, ErrorKind};

use tokio::io::{AsyncRead, AsyncReadExt};

pub(crate) const LEGACY_PING: u8 = 0xFE;
/// Covers the longest legal handshake: a 255-character address of up to three bytes each, as vanilla reads it.
const MAX_HANDSHAKE: usize = 1024;
const MAX_ADDRESS_BYTES: usize = 255 * 3;
const MAX_PACKET: usize = 2048;
const HANDSHAKE: i32 = 0x00;
const STATUS_REQUEST: i32 = 0x00;
const STATUS_RESPONSE: i32 = 0x00;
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
	/// The address with Forge's markers, one trailing dot and upper case removed.
	pub host: String,
	pub intent: Intent,
	/// The bytes the handshake took, length prefix included.
	pub len: usize,
}

pub(crate) struct Packet {
	pub id: i32,
	pub payload: Vec<u8>,
}

fn invalid(message: &str) -> io::Error {
	io::Error::new(ErrorKind::InvalidData, message.to_owned())
}

enum VarInt {
	Value(i32, usize),
	Incomplete,
}

fn peek_varint(buffer: &[u8]) -> io::Result<VarInt> {
	let mut value = 0u32;
	for (index, &byte) in buffer.iter().enumerate() {
		if index == 5 {
			return Err(invalid("a VarInt is longer than five bytes"));
		}
		value |= u32::from(byte & 0x7F) << (7 * index);
		if byte & 0x80 == 0 {
			return Ok(VarInt::Value(value as i32, index + 1));
		}
	}
	if buffer.len() >= 5 {
		return Err(invalid("a VarInt is longer than five bytes"));
	}
	Ok(VarInt::Incomplete)
}

fn take_varint(buffer: &mut &[u8]) -> io::Result<i32> {
	match peek_varint(buffer)? {
		VarInt::Value(value, len) => {
			*buffer = &buffer[len..];
			Ok(value)
		}
		VarInt::Incomplete => Err(invalid("a packet ends inside a VarInt")),
	}
}

fn take_string<'a>(buffer: &mut &'a [u8], max_bytes: usize) -> io::Result<&'a str> {
	let length = usize::try_from(take_varint(buffer)?).map_err(|_| invalid("a string has a negative length"))?;
	if length > max_bytes || length > buffer.len() {
		return Err(invalid("a string is longer than allowed"));
	}
	let (bytes, rest) = buffer.split_at(length);
	*buffer = rest;
	std::str::from_utf8(bytes).map_err(|_| invalid("a string is not UTF-8"))
}

/// The frame's total length once its length prefix is readable.
fn frame_len(buffer: &[u8], max: usize) -> io::Result<Option<(usize, usize)>> {
	let VarInt::Value(length, prefix) = peek_varint(buffer)? else { return Ok(None) };
	let length = usize::try_from(length).map_err(|_| invalid("a packet has a negative length"))?;
	if length == 0 || length > max {
		return Err(invalid("a packet has an unexpected length"));
	}
	Ok(Some((prefix, length)))
}

/// Parses the handshake at the start of `buffer`, or returns `None` while more bytes are needed.
pub(crate) fn parse_handshake(buffer: &[u8]) -> io::Result<Option<Handshake>> {
	let Some((prefix, length)) = frame_len(buffer, MAX_HANDSHAKE)? else { return Ok(None) };
	if buffer.len() < prefix + length {
		return Ok(None);
	}
	let mut body = &buffer[prefix..prefix + length];
	if take_varint(&mut body)? != HANDSHAKE {
		return Err(invalid("the first packet is not a handshake"));
	}
	let protocol = take_varint(&mut body)?;
	let host = normalize_address(take_string(&mut body, MAX_ADDRESS_BYTES)?);
	if body.len() < 2 {
		return Err(invalid("the handshake has no port"));
	}
	body = &body[2..];
	let intent = match take_varint(&mut body)? {
		1 => Intent::Status,
		2 | 3 => Intent::Login,
		_ => return Err(invalid("the handshake asks for an unknown state")),
	};
	Ok(Some(Handshake { protocol, host, intent, len: prefix + length }))
}

/// Forge appends `\0FML\0`, `\0FML2\0` or `\0FML3\0` to the address, so everything from the first
/// NUL on is dropped.
fn normalize_address(address: &str) -> String {
	let host = address.split('\0').next().unwrap_or_default();
	host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase()
}

pub(crate) async fn read_packet<R: AsyncRead + Unpin>(reader: &mut R) -> io::Result<Packet> {
	let mut prefix = Vec::with_capacity(5);
	let length = loop {
		prefix.push(reader.read_u8().await?);
		if let Some((_, length)) = frame_len(&prefix, MAX_PACKET)? {
			break length;
		}
	};
	let mut body = vec![0; length];
	reader.read_exact(&mut body).await?;
	let mut cursor = body.as_slice();
	let id = take_varint(&mut cursor)?;
	Ok(Packet { id, payload: cursor.to_vec() })
}

pub(crate) fn is_status_request(packet: &Packet) -> bool {
	packet.id == STATUS_REQUEST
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

#[cfg(test)]
pub(crate) fn handshake_packet(protocol: i32, address: &str, next: i32) -> Vec<u8> {
	let mut payload = Vec::new();
	put_varint(&mut payload, protocol);
	put_string(&mut payload, address);
	payload.extend_from_slice(&25565u16.to_be_bytes());
	put_varint(&mut payload, next);
	frame(HANDSHAKE, &payload)
}

#[cfg(test)]
#[path = "protocol_tests.rs"]
mod tests;
