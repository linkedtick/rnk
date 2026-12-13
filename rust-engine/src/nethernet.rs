//! NetherNet LAN discovery (UDP 7551) — how Minecraft 1.26.50+ clients
//! fill Friends → LAN Games. The client removed RakNet discovery
//! (UDP 19132) entirely in 26.60, so a relay that only answers
//! unconnected pings is invisible to current builds: their discovery
//! broadcast simply never arrives on 19132.

use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use aes::Aes256;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

const ID_REQUEST: u16 = 0;
const ID_RESPONSE: u16 = 1;
const SERVER_DATA_VERSION: u8 = 7;
const CONNECTION_TYPE_LAN_SIGNALING: i32 = 4;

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
    if pad == 0 || pad > 16 || pad > data.len() { return None; }
    if !data[data.len() - pad..].iter().all(|&b| b as usize == pad) { return None; }
    Some(&data[..data.len() - pad])
}

fn aes_ecb_encrypt(key: &[u8; 32], src: &[u8]) -> Vec<u8> {
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let padded = pkcs7_pad(src);
    let mut out = padded.clone();
    for block in out.chunks_exact_mut(16) { cipher.encrypt_block(GenericArray::from_mut_slice(block)); }
    out
}

fn aes_ecb_decrypt(key: &[u8; 32], src: &[u8]) -> Option<Vec<u8>> {
    if src.is_empty() || src.len() % 16 != 0 { return None; }
    let cipher = Aes256::new(GenericArray::from_slice(key));
    let mut out = src.to_vec();
    for block in out.chunks_exact_mut(16) { use aes::cipher::BlockDecrypt; cipher.decrypt_block(GenericArray::from_mut_slice(block)); }
    pkcs7_unpad(&out).map(<[u8]>::to_vec)
}

fn hmac_sha256(key: &[u8; 32], payload: &[u8]) -> [u8; 32] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(payload);
    mac.finalize().into_bytes().into()
}

fn decrypt_wire(wire: &[u8]) -> Option<Vec<u8>> {
    if wire.len() < 32 + 16 || (wire.len() - 32) % 16 != 0 { return None; }
    let key = key();
    let payload = aes_ecb_decrypt(&key, &wire[32..])?;
    let mac = hmac_sha256(&key, &payload);
    if wire[..32] != mac { return None; }
    Some(payload)
}

fn read_u16(b: &[u8]) -> Option<u16> { Some(u16::from_le_bytes(b.get(..2)?.try_into().ok()?)) }
fn read_u64(b: &[u8]) -> Option<u64> { Some(u64::from_le_bytes(b.get(..8)?.try_into().ok()?)) }

pub fn packet_id(wire: &[u8]) -> Option<u16> {
    let payload = decrypt_wire(wire)?;
    if payload.len() < 2 + 2 + 8 + 8 { return None; }
    let declared = read_u16(&payload[..2])? as usize;
    if declared > payload.len() { return None; }
    read_u16(&payload[2..4])
}

pub fn parse_request(wire: &[u8]) -> Option<u64> {
    let payload = decrypt_wire(wire)?;
    if payload.len() < 2 + 2 + 8 + 8 { return None; }
    let declared = read_u16(&payload[..2])? as usize;
    if declared > payload.len() { return None; }
    let id = read_u16(&payload[2..4])?;
    if id != 0 { return None; }
    read_u64(&payload[4..12])
}

fn seal(sender_id: u64, packet_id: u16, body: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(2 + 8 + 8 + body.len());
    buf.extend_from_slice(&packet_id.to_le_bytes());
    buf.extend_from_slice(&sender_id.to_le_bytes());
    buf.extend_from_slice(&0u64.to_le_bytes());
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
    while v >= 0x80 { out.push((v as u8) | 0x80); v >>= 7; }
    out.push(v as u8);
}

fn write_varint(out: &mut Vec<u8>, v: i32) {
    let mut u = (v as u32) << 1;
    if v < 0 { u = !u; }
    write_varuint(out, u);
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_varuint(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

pub fn build_server_data(protocol: i32, version: &str, nonce_hex: &str) -> Vec<u8> {
    let mut b = Vec::with_capacity(96);
    b.push(7);
    write_str(&mut b, "BedrockRelay");
    write_varint(&mut b, protocol);
    write_str(&mut b, version);
    write_str(&mut b, "BedrockRelay");
    write_varint(&mut b, 0);
    write_varint(&mut b, 10);
    write_varint(&mut b, 0);
    b.push(0);
    b.push(0);
    b.push(1);
    b.push(1);
    write_str(&mut b, nonce_hex);
    write_varint(&mut b, 4);
    b
}

pub fn build_response(sender_id: u64, server_data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + server_data.len());
    body.extend_from_slice(&(server_data.len() as u32).to_le_bytes());
    body.extend_from_slice(server_data);
    seal(sender_id, 1, &body)
}
