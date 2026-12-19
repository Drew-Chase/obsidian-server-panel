use super::*;

fn parse(bytes: &[u8]) -> Handshake {
	parse_handshake(bytes).unwrap().expect("a complete handshake")
}

#[test]
fn varints_survive_a_round_trip() {
	for value in [0, 1, 127, 128, 255, 25565, 2_097_151, i32::MAX, -1, i32::MIN] {
		let mut bytes = Vec::new();
		put_varint(&mut bytes, value);
		assert_eq!(take_varint(&mut bytes.as_slice()).unwrap(), value, "{value}");
	}
}

#[test]
fn a_varint_longer_than_five_bytes_is_refused() {
	assert!(peek_varint(&[0x80; 5]).is_err());
	assert!(peek_varint(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]).is_err());
	assert!(matches!(peek_varint(&[0x80, 0x80]).unwrap(), VarInt::Incomplete));
}

#[test]
fn handshakes_name_their_host_and_intent() {
	let status = parse(&handshake_packet(769, "survival.drew.example.com", 1));
	assert_eq!(status.protocol, 769);
	assert_eq!(status.host, "survival.drew.example.com");
	assert_eq!(status.intent, Intent::Status);
	assert_eq!(parse(&handshake_packet(769, "a.b", 2)).intent, Intent::Login);
	assert_eq!(parse(&handshake_packet(769, "a.b", 3)).intent, Intent::Login);
	assert!(parse_handshake(&handshake_packet(769, "a.b", 9)).is_err());
}

#[test]
fn forge_markers_trailing_dots_and_case_are_normalised() {
	for address in [
		"Survival.Drew.Example.com",
		"survival.drew.example.com.",
		"survival.drew.example.com\0FML\0",
		"survival.drew.example.com\0FML2\0",
		"SURVIVAL.drew.example.com.\0FML3\0",
	] {
		assert_eq!(parse(&handshake_packet(765, address, 2)).host, "survival.drew.example.com", "{address:?}");
	}
}

#[test]
fn partial_handshakes_wait_for_more_bytes() {
	let packet = handshake_packet(769, "survival.drew.example.com", 2);
	for cut in 0..packet.len() {
		assert!(parse_handshake(&packet[..cut]).unwrap().is_none(), "cut at {cut}");
	}
}

#[test]
fn the_handshake_length_excludes_what_follows() {
	let mut bytes = handshake_packet(769, "a.example.com", 2);
	let len = bytes.len();
	bytes.extend_from_slice(&[0x05, 0x00, 0x03, b'b', b'o', b'b']);
	assert_eq!(parse(&bytes).len, len);
}

#[test]
fn oversized_and_foreign_first_packets_are_refused() {
	let mut long = Vec::new();
	put_varint(&mut long, (MAX_HANDSHAKE + 1) as i32);
	assert!(parse_handshake(&long).is_err());
	assert!(parse_handshake(&frame(0x05, &[1, 2, 3])).is_err());
	assert!(parse_handshake(&[0x00]).is_err());
	let address = "a".repeat(MAX_ADDRESS_BYTES + 1);
	assert!(parse_handshake(&handshake_packet(769, &address, 2)).is_err());
}

#[tokio::test]
async fn packets_read_from_a_stream() {
	let mut bytes = frame(STATUS_REQUEST, &[]);
	bytes.extend(pong(&42i64.to_be_bytes()));
	let mut reader = bytes.as_slice();
	assert!(is_status_request(&read_packet(&mut reader).await.unwrap()));
	let ping = read_packet(&mut reader).await.unwrap();
	assert_eq!(ping.id, PING);
	assert_eq!(ping.payload, 42i64.to_be_bytes());
}

#[test]
fn replies_carry_their_text() {
	let reply = login_disconnect(r#"{"text":"No server at this address"}"#);
	let mut cursor = reply.as_slice();
	let length = take_varint(&mut cursor).unwrap() as usize;
	assert_eq!(length, cursor.len());
	assert_eq!(take_varint(&mut cursor).unwrap(), LOGIN_DISCONNECT);
	assert_eq!(take_string(&mut cursor, 1000).unwrap(), r#"{"text":"No server at this address"}"#);
}
