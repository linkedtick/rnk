//! NetherNet LAN discovery (UDP 7551) — how Minecraft 1.26.50+ clients
//! fill Friends → LAN Games. The client removed RakNet discovery
//! (UDP 19132) entirely in 26.60, so a relay that only answers
//! unconnected pings is invisible to current builds: their discovery
//! broadcast simply never arrives on 19132.
//!
//! Wire format reverse-engineered by df-mc (`nethernet-spec`, MIT) and
//! implemented byte-for-byte by `go-nethernet` / PrismarineJS
//! `bedrock-protocol` (verified against captures of official servers):
//!
//! ```text
//! wire      = HMAC-SHA256(key, payload)[32] || AES-256-ECB-PKCS7(key, payload)
//! payload   = len(u16 LE, including itself) || header || body
//! header    = packet id (u16 LE) || sender id (u64 LE) || discovery version (u64 LE, 0 before 1.26.70)
//! key       = SHA-256(0xdeadbeef as little-endian u64)   // 0xdeadbeef = "Application ID"
//! ```
//!
//! `DiscoveryResponsePacket` (id 1) body = `ServerData` length-prefixed
//! with a u32 vanilla writes and ignores on read. `ServerData` v7 layout
//! (varuint32-prefixed strings, zigzag varint numbers) comes from
//! go-nethernet's `discovery/server_data.go`, which matches official
//! 1.26.50+ captures.

use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use aes::Aes256;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// Discovery packet IDs (df-mc nethernet-spec).
const ID_REQUEST: u16 = 0;
const ID_RESPONSE: u16 = 1;

/// `ServerData` layout version current clients read (7 since 1.26.50).
const SERVER_DATA_VERSION: u8 = 7;

/// Connection type 4 = "LAN as signaling for NetherNet" (vanilla value).
const CONNECTION_TYPE_LAN_SIGNALING: i32 = 4;

/// The shared discovery key: SHA-256 over `0xdeadbeef` written as a
/// little-endian u64 (go-nethernet `discovery/crypto.go`).
fn key() -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(0xdeadbeefu64.to_le_bytes());
    hasher.finalize().into()
}

fn pkcs7_pad(data: &[u8]) -> Vec<u8> {
    let pad = 16 - (data.len() % 16);
    let mut out = Vec::with_capacity(data.len() + pad);
    out.extend_from_slice(data);
    out.extend(std::iter::repeat_n(pad as u8, pad));
    out
}

fn pkcs7_unpad(data: &[u8]) -> Option<&[u8]> {
    let pad = *data.last()? as usize;
    if pad == 0 || pad > 16 || pad > data.len() {
        return None;
    }
    if !data[data.len() - pad..].iter().all(|&b| b as usize == pad) {
        return None;
    }
    Some(&data[..data.len() - pad])
}

/// AES-256-ECB over PKCS7-padded blocks.
fn aes_ecb_encrypt(key: &[u8; 32], src: &[u8]) -> Vec<u8> {
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let padded = pkcs7_pad(src);
    let mut out = padded.clone();
    for block in out.chunks_exact_mut(16) {
        cipher.encrypt_block(GenericArray::from_mut_slice(block));
    }
    out
}

fn aes_ecb_decrypt(key: &[u8; 32], src: &[u8]) -> Option<Vec<u8>> {
    if src.is_empty() || src.len() % 16 != 0 {
        return None;
    }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut out = src.to_vec();
    for block in out.chunks_exact_mut(16) {
        use aes::cipher::BlockDecrypt;
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    pkcs7_unpad(&out).map(<[u8]>::to_vec)
}

fn hmac_sha256(key: &[u8; 32], payload: &[u8]) -> [u8; 32] {
    // Mac::new_from_slice is ambiguous with KeyInit's (both traits are in
    // scope for the AES side), so name the trait explicitly.
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key)
        .expect("hmac accepts any key length");
    mac.update(payload);
    mac.finalize().into_bytes().into()
}

/// Decrypts a discovery wire packet and verifies its HMAC checksum.
/// Returns the plaintext payload (length prefix included).
fn decrypt_wire(wire: &[u8]) -> Option<Vec<u8>> {
    if wire.len() < 32 + 16 || (wire.len() - 32) % 16 != 0 {
        return None;
    }
    let key = key();
    let payload = aes_ecb_decrypt(&key, &wire[32..])?;
    let mac = hmac_sha256(&key, &payload);
    if wire[..32] != mac {
        return None;
    }
    Some(payload)
}

fn read_u16(b: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(..2)?.try_into().ok()?))
}

fn read_u64(b: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(..8)?.try_into().ok()?))
}

/// Returns the packet id of any well-formed discovery packet (0 request,
/// 1 response, 2 message), or `None` if the wire bytes fail decryption,
/// the HMAC check, or the length checks.
pub fn packet_id(wire: &[u8]) -> Option<u16> {
    let payload = decrypt_wire(wire)?;
    if payload.len() < 2 + 2 + 8 + 8 {
        return None;
    }
    let declared = read_u16(&payload[..2])? as usize;
    if declared > payload.len() {
        return None;
    }
    read_u16(&payload[2..4])
}

/// Returns the sender ID of a valid `DiscoveryRequestPacket`, or `None`
/// for anything that is not a well-formed request (bad HMAC, wrong
/// packet id, truncated payload).
pub fn parse_request(wire: &[u8]) -> Option<u64> {
    let payload = decrypt_wire(wire)?;
    // payload = len(u16) || header(id u16, sender u64, version u64) || body
    if payload.len() < 2 + 2 + 8 + 8 {
        return None;
    }
    let declared = read_u16(&payload[..2])? as usize;
    if declared > payload.len() {
        return None;
    }
    let id = read_u16(&payload[2..4])?;
    if id != ID_REQUEST {
        return None;
    }
    read_u64(&payload[4..12])
}

/// Encodes one discovery packet: HMAC prefix + AES-ECB body.
fn seal(sender_id: u64, packet_id: u16, body: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(2 + 8 + 8 + body.len());
    buf.extend_from_slice(&packet_id.to_le_bytes());
    buf.extend_from_slice(&sender_id.to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes()); // discovery version: 0 before 1.26.70
    buf.extend_from_slice(body);
    let mut payload = Vec::with_capacity(buf.len() + 2);
    payload.extend_from_slice(&((buf.len() + 2) as u16).to_le_bytes());
    payload.extend_from_slice(&buf);
    let key = key();
    let mut wire = hmac_sha256(&key, &payload).to_vec();
    wire.extend_from_slice(&aes_ecb_encrypt(&key, &payload));
    wire
}

fn write_varuint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// Zigzag + varuint — the signed integer encoding of ServerData v7.
fn write_varint(out: &mut Vec<u8>, v: i32) {
    let mut u = (v as u32) << 1;
    if v < 0 {
        u = !u;
    }
    write_varuint(out, u);
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_varuint(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

/// Builds the `ServerData` v7 world card the client displays under
/// Friends → LAN Games.
///
/// * `protocol` / `version` — the upstream's real protocol number and
///   version string so the card is not marked incompatible.
/// * `nonce_hex` — random per-session id; the client must echo it in the
///   Login packet's `Nonce` when it joins (needed by the signaling stage).
pub fn build_server_data(protocol: i32, version: &str, nonce_hex: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(96);
    b.push(SERVER_DATA_VERSION);
    write_str(&mut b, "BedrockRelay"); // ServerName (below the world name)
    write_varint(&mut b, protocol);
    write_str(&mut b, version);
    write_str(&mut b, "BedrockRelay"); // LevelName (top of the card)
    write_varint(&mut b, 0); // player count
    write_varint(&mut b, 10); // max players
    write_varint(&mut b, 0); // game type: survival
    b.push(0); // editor world
    b.push(0); // hardcore
    b.push(1); // accepts online (Xbox) auth — relayed upstream
    b.push(1); // accepts self-signed (LAN) auth
    write_str(&mut b, nonce_hex);
    write_varint(&mut b, CONNECTION_TYPE_LAN_SIGNALING);
    b
}

/// Builds the full wire bytes of a `DiscoveryResponsePacket` advertising
/// the relay's world card.
///
/// The `ServerData` payload travels **hex-encoded** (ASCII hex of every
/// byte) behind a u32 length — go-nethernet's `ResponsePacket.Write`
/// hex-encodes before writing, and the df-mc spec calls the field a
/// "hex-encoded ServerData payload". Vanilla ignores the length on read
/// and decodes the rest as hex.
pub fn build_response(sender_id: u64, server_data: &[u8]) -> Vec<u8> {
    let hex_str: String = server_data.iter().map(|b| format!("{b:02x}")).collect();
    let hex_bytes = hex_str.as_bytes();
    let mut body = Vec::with_capacity(4 + hex_bytes.len());
    body.extend_from_slice(&(hex_bytes.len() as u32).to_le_bytes());
    body.extend_from_slice(hex_bytes);
    seal(sender_id, ID_RESPONSE, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a request exactly the way vanilla clients do, to prove
    /// `parse_request` accepts real traffic.
    fn craft_request(sender: u64) -> Vec<u8> {
        seal(sender, ID_REQUEST, &[])
    }

    #[test]
    fn request_roundtrip() {
        let wire = craft_request(0x0123_4567_89AB_CDEF);
        assert_eq!(parse_request(&wire), Some(0x0123_4567_89AB_CDEF));
    }

    #[test]
    fn response_parses_as_wellformed_packet() {
        let data = build_server_data(2225, "1.26.66", "deadbeefdeadbeef");
        let wire = build_response(0x1111_2222_3333_4444, &data);
        let payload = decrypt_wire(&wire).expect("response must decrypt");
        let declared = read_u16(&payload[..2]).unwrap() as usize;
        assert_eq!(declared, payload.len(), "length prefix counts itself");
        assert_eq!(read_u16(&payload[2..4]), Some(ID_RESPONSE));
        assert_eq!(read_u64(&payload[4..12]), Some(0x1111_2222_3333_4444));
        // body = u32 len + HEX-ENCODED ServerData (vanilla hex-decodes it)
        let body = &payload[2 + 2 + 8 + 8..];
        let sd_len = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
        assert_eq!(sd_len, data.len() * 2, "hex doubles the byte count");
        let hex_str = std::str::from_utf8(&body[4..4 + sd_len]).expect("hex is ascii");
        let decoded = (0..hex_str.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex_str[i..i + 2], 16).unwrap())
            .collect::<Vec<u8>>();
        assert_eq!(decoded, data, "hex roundtrip recovers ServerData");
    }

    #[test]
    fn response_body_is_hex() {
        let data = build_server_data(2225, "1.26.66", "aabb");
        let wire = build_response(1, &data);
        let payload = decrypt_wire(&wire).unwrap();
        let body = &payload[2 + 2 + 8 + 8..];
        let len = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
        let hex_part = &body[4..4 + len];
        assert!(hex_part.iter().all(|b| b.is_ascii_hexdigit()), "must be hex ascii");
        assert_eq!(hex_part.len() % 2, 0);
    }

    #[test]
    fn server_data_v7_layout() {
        let data = build_server_data(2225, "1.26.66", "aabb");
        assert_eq!(data[0], 7, "layout version");
        // ServerName "BedrockRelay"
        assert_eq!(data[1], 12);
        assert_eq!(&data[2..14], b"BedrockRelay");
        // Protocol zigzag(2225) = 4450 → LEB128 [0xE2, 0x22]... verify decode
        let mut v = 0u32;
        let mut shift = 0;
        let mut i = 14;
        loop {
            let byte = data[i];
            i += 1;
            v |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        let zigzag = if v & 1 == 0 { (v >> 1) as i32 } else { (!((v >> 1)) as i32) };
        assert_eq!(zigzag, 2225, "protocol roundtrip");
        // Version string
        assert_eq!(data[i], 8);
        assert_eq!(&data[i + 1..i + 9], b"1.26.66");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_request(&[0u8; 64]).is_none(), "bad hmac");
        assert!(parse_request(&[]).is_none(), "empty");
        let mut wire = craft_request(7);
        wire[40] ^= 0xff; // corrupt ciphertext block
        assert!(parse_request(&wire).is_none(), "corrupt body");
    }

    #[test]
    fn pkcs7_roundtrip() {
        for len in [0usize, 1, 15, 16, 17, 31, 32, 100] {
            let src = vec![0xABu8; len];
            let padded = pkcs7_pad(&src);
            assert_eq!(padded.len() % 16, 0);
            assert_eq!(pkcs7_unpad(&padded), Some(&src[..]));
        }
    }
}
