//! RakNet transport codec + Bedrock server-list ping parsing.
//!
//! Everything here is byte-level wire format: unconnected ping/pong (the
//! RakNet handshake every Bedrock server answers), the open-connection
//! request/reply packets used to probe a real connection, and connected
//! datagram/frame parsing for the reliability layer.

use std::net::{Ipv4Addr, SocketAddr};

/// The16-byte RakNet magic prefix.
/// The real RakNet/Bedrock `OFFLINE_MESSAGE_DATA_ID` (RakLib's well-known
/// constant, verified against pmmp/RakLib, go-raknet and the
/// bedrock-compass golden bytes). Servers silently drop pings whose magic
/// differs — an earlier copy of these bytes was wrong and made every Test
/// probe time out against every server.
pub const MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];

pub const UNCONNECTED_PING: u8 = 0x01;
pub const UNCONNECTED_PONG: u8 = 0x1c;
pub const OPEN_CONN_REQ_1: u8 = 0x05;
pub const OPEN_CONN_REPLY_1: u8 = 0x06;
pub const OPEN_CONN_REQ_2: u8 = 0x07;
pub const OPEN_CONN_REPLY_2: u8 = 0x08;
pub const INCOMPATIBLE_PROTOCOL: u8 = 0x19;

/// RakNet protocol version Minecraft uses.
pub const RAKNET_PROTOCOL: u8 = 11;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `0x01 | time(i64be) | MAGIC | client_guid(i64be)`
pub fn build_unconnected_ping(time_ms: i64, client_guid: u64) -> Vec<u8> {
    build_unconnected_ping_typed(UNCONNECTED_PING, time_ms, client_guid)
}

/// Same as [`build_unconnected_ping`] with an explicit packet id:
/// `0x01` (unconnected ping) or `0x02` (ping open connections). Some
/// proxies and bot-filtered servers answer only one of the two, so the
/// prober alternates.
pub fn build_unconnected_ping_typed(id: u8, time_ms: i64, client_guid: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(33);
    out.push(id);
    out.extend_from_slice(&time_ms.to_be_bytes());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(client_guid as i64).to_be_bytes());
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pong {
    pub time_ms: i64,
    pub server_guid: u64,
    /// The `MCPE;…` server-id string carried by the pong.
    pub motd: String,
}

/// `0x1c | time(i64be) | server_guid(i64be) | MAGIC | len(u16be) | motd`
///
/// The real Bedrock/RakNet pong — verified against pmmp/RakLib,
/// CloudburstMC/Network, go-raknet and the Bedrock protocol docs — carries
/// the guid *before* the magic and a big-endian length-prefixed string;
/// there is no address/MTU/security block (that layout belongs to the
/// open-connection replies).
pub fn parse_unconnected_pong(buf: &[u8]) -> Result<Pong, String> {
    if buf.len() < 35 || buf[0] != UNCONNECTED_PONG {
        return Err("not an unconnected pong".into());
    }
    if buf[17..33] != MAGIC {
        return Err("bad pong magic".into());
    }
    let time_ms = i64::from_be_bytes(buf[1..9].try_into().unwrap());
    let server_guid = u64::from_be_bytes(buf[9..17].try_into().unwrap());
    let len = u16::from_be_bytes(buf[33..35].try_into().unwrap()) as usize;
    if buf.len() < 35 + len {
        return Err("pong truncated (motd)".into());
    }
    let motd = String::from_utf8_lossy(&buf[35..35 + len]).into_owned();
    Ok(Pong { time_ms, server_guid, motd })
}

/// Builds a wire-correct unconnected pong (the format above).
pub fn build_unconnected_pong(time_ms: i64, server_guid: u64, motd: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(35 + motd.len());
    out.push(UNCONNECTED_PONG);
    out.extend_from_slice(&time_ms.to_be_bytes());
    out.extend_from_slice(&server_guid.to_be_bytes());
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&(motd.len() as u16).to_be_bytes());
    out.extend_from_slice(motd.as_bytes());
    out
}

/// RakNet address: `4 | ip(octets) | port(u16be)` for IPv4,
/// `6 | ip(16) | port(u16be)` for IPv6.
fn parse_addr(buf: &[u8]) -> Result<(SocketAddr, usize), String> {
    match buf.first().copied() {
        Some(4) if buf.len() >= 7 => {
            let ip = Ipv4Addr::new(buf[1], buf[2], buf[3], buf[4]);
            let port = u16::from_be_bytes(buf[5..7].try_into().unwrap());
            Ok((SocketAddr::from((ip, port)), 7))
        }
        Some(6) if buf.len() >= 19 => {
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[1..17]);
            let port = u16::from_be_bytes(buf[17..19].try_into().unwrap());
            Ok((SocketAddr::from((std::net::Ipv6Addr::from(octets), port)), 19))
        }
        _ => Err("bad address family".into()),
    }
}

pub fn encode_addr(addr: SocketAddr) -> Vec<u8> {
    let mut out = Vec::with_capacity(19);
    match addr {
        SocketAddr::V4(v4) => {
            out.push(4);
            out.extend_from_slice(&v4.ip().octets());
            out.extend_from_slice(&v4.port().to_be_bytes());
        }
        SocketAddr::V6(v6) => {
            out.push(6);
            out.extend_from_slice(&v6.ip().octets());
            out.extend_from_slice(&v6.port().to_be_bytes());
        }
    }
    out
}

/// The semicolon-separated MOTD string a Bedrock server returns inside a
/// pong (`MCPE;name;protocol;version;players;max;guid;submotd;mode;…`).
#[derive(Debug, Clone, PartialEq)]
pub struct McpeInfo {
    pub name: String,
    pub motd: String,
    pub sub_motd: String,
    pub protocol: String,
    pub version: String,
    pub players: u32,
    pub max_players: u32,
    pub server_id: String,
    pub gamemode: String,
    pub port_v4: Option<u16>,
    pub port_v6: Option<u16>,
}

pub fn parse_mcpe_string(s: &str) -> McpeInfo {
    let parts: Vec<&str> = s.split(';').collect();
    let get = |i: usize| parts.get(i).copied().unwrap_or("").to_string();
    let num = |i: usize| parts.get(i).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let port = |i: usize| parts.get(i).and_then(|v| v.parse::<u16>().ok());
    McpeInfo {
        name: get(1),
        motd: get(1),
        sub_motd: get(7),
        protocol: get(2),
        version: get(3),
        players: num(4),
        max_players: num(5),
        server_id: get(6),
        gamemode: get(8),
        port_v4: port(10),
        port_v6: port(11),
    }
}

/// Extracts the MOTD payload from a pong.
pub fn pong_info(pong_payload: &[u8]) -> Option<McpeInfo> {
    let pong = parse_unconnected_pong(pong_payload).ok()?;
    Some(parse_mcpe_string(&pong.motd))
}

/// `0x05 | MAGIC | protocol(u8) | padding to MTU`
pub fn build_open_conn_req1(mtu: u16) -> Vec<u8> {
    let mut out = vec![0u8; mtu as usize];
    out[0] = OPEN_CONN_REQ_1;
    out[1..17].copy_from_slice(&MAGIC);
    out[17] = RAKNET_PROTOCOL;
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConnReply1 {
    pub security: bool,
    pub server_guid: u64,
    pub mtu: u16,
}

/// `0x06 | MAGIC | security(u8) | guid(i64be) | mtu(u16be)`
pub fn parse_open_conn_reply1(buf: &[u8]) -> Result<ConnReply1, String> {
    if buf.len() < 28 || buf[0] != OPEN_CONN_REPLY_1 || buf[1..17] != MAGIC {
        return Err("not an open-connection reply1".into());
    }
    Ok(ConnReply1 {
        security: buf[17] != 0,
        server_guid: u64::from_be_bytes(buf[18..26].try_into().unwrap()),
        mtu: u16::from_be_bytes(buf[26..28].try_into().unwrap()),
    })
}

/// `0x07 | MAGIC | addr | mtu(u16be) | guid(i64be)`
pub fn build_open_conn_req2(server: SocketAddr, mtu: u16, client_guid: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.push(OPEN_CONN_REQ_2);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&encode_addr(server));
    out.extend_from_slice(&mtu.to_be_bytes());
    out.extend_from_slice(&(client_guid as i64).to_be_bytes());
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConnReply2 {
    pub server_guid: u64,
    pub mtu: u16,
    pub security: bool,
}

/// `0x08 | MAGIC | guid(i64be) | mtu(u16be) | security(u8)`
pub fn parse_open_conn_reply2(buf: &[u8]) -> Result<ConnReply2, String> {
    if buf.len() < 28 || buf[0] != OPEN_CONN_REPLY_2 || buf[1..17] != MAGIC {
        return Err("not an open-connection reply2".into());
    }
    Ok(ConnReply2 {
        server_guid: u64::from_be_bytes(buf[17..25].try_into().unwrap()),
        mtu: u16::from_be_bytes(buf[25..27].try_into().unwrap()),
        security: buf[27] != 0,
    })
}

// ---------------------------------------------------------------------------
// Connected datagrams and frames (reliability layer)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reliability {
    Unreliable,
    UnreliableSequenced,
    Reliable,
    ReliableOrdered,
    ReliableSequenced,
    UnreliableAck,
    ReliableAck,
    ReliableOrderedAck,
}

impl Reliability {
    pub fn from_u8(v: u8) -> Result<Self, String> {
        Ok(match v {
            0 => Reliability::Unreliable,
            1 => Reliability::UnreliableSequenced,
            2 => Reliability::Reliable,
            3 => Reliability::ReliableOrdered,
            4 => Reliability::ReliableSequenced,
            5 => Reliability::UnreliableAck,
            6 => Reliability::ReliableAck,
            7 => Reliability::ReliableOrderedAck,
            _ => return Err(format!("bad reliability {v}")),
        })
    }
    pub fn to_u8(self) -> u8 {
        self as u8
    }
    fn has_reliable_index(self) -> bool {
        matches!(
            self,
            Reliability::Reliable
                | Reliability::ReliableOrdered
                | Reliability::ReliableSequenced
                | Reliability::ReliableAck
                | Reliability::ReliableOrderedAck
        )
    }
    fn has_order_info(self) -> bool {
        matches!(
            self,
            Reliability::UnreliableSequenced
                | Reliability::ReliableOrdered
                | Reliability::ReliableSequenced
                | Reliability::ReliableOrderedAck
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitInfo {
    pub count: u32,
    pub id: u32,
    pub index: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub reliability: Reliability,
    pub reliable_index: Option<u32>,
    pub order_channel: Option<u8>,
    pub order_index: Option<u32>,
    pub split: Option<SplitInfo>,
    pub payload: Vec<u8>,
}

/// Parses the frames of a connected datagram:
/// `flags(u8) | seq(u24le) | frames…`
/// Each frame: `reliability<<5 | split<<4 (u8) | len(u16be) | [reliable u24le]
/// | [order: channel u8 + u24le] | [split: count u32be + id u32be + index
/// u32be] | payload`.
pub fn parse_frames(datagram: &[u8]) -> Result<(u32, Vec<Frame>), String> {
    if datagram.is_empty() {
        return Err("empty datagram".into());
    }
    let flags = datagram[0];
    if flags & 0x80 == 0 {
        return Err("not a connected datagram".into());
    }
    if datagram.len() < 4 {
        return Err("datagram too short".into());
    }
    let seq = u32::from_le_bytes([datagram[1], datagram[2], datagram[3], 0]);
    let mut off = 4;
    let mut frames = Vec::new();
    while off < datagram.len() {
        if off + 3 > datagram.len() {
            return Err("frame header truncated".into());
        }
        let head = datagram[off];
        off += 1;
        let reliability = Reliability::from_u8((head & 0xe0) >> 5)?;
        let split = head & 0x10 != 0;
        let len = u16::from_be_bytes([datagram[off], datagram[off + 1]]) as usize;
        off += 2;
        if off + len > datagram.len() {
            return Err("frame payload truncated".into());
        }
        let reliable_index = if reliability.has_reliable_index() {
            if off + 3 > datagram.len() {
                return Err("reliable index truncated".into());
            }
            let idx = u32::from_le_bytes([datagram[off], datagram[off + 1], datagram[off + 2], 0]);
            off += 3;
            Some(idx)
        } else {
            None
        };
        let (order_channel, order_index) = if reliability.has_order_info() {
            if off + 4 > datagram.len() {
                return Err("order info truncated".into());
            }
            let ch = datagram[off];
            let idx = u32::from_le_bytes([datagram[off + 1], datagram[off + 2], datagram[off + 3], 0]);
            off += 4;
            (Some(ch), Some(idx))
        } else {
            (None, None)
        };
        let split_info = if split {
            if off + 12 > datagram.len() {
                return Err("split info truncated".into());
            }
            let count = u32::from_be_bytes(datagram[off..off + 4].try_into().unwrap());
            let id = u32::from_be_bytes(datagram[off + 4..off + 8].try_into().unwrap());
            let index = u32::from_be_bytes(datagram[off + 8..off + 12].try_into().unwrap());
            off += 12;
            Some(SplitInfo { count, id, index })
        } else {
            None
        };
        let payload = datagram[off..off + len].to_vec();
        off += len;
        frames.push(Frame {
            reliability,
            reliable_index,
            order_channel,
            order_index,
            split: split_info,
            payload,
        });
    }
    Ok((seq, frames))
}

/// Encodes a connected datagram (the inverse of [`parse_frames`]).
pub fn encode_frames(seq: u32, frames: &[Frame]) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.push(0x84); // valid connected datagram, no acks piggybacked
    out.extend_from_slice(&seq.to_le_bytes()[..3]);
    for f in frames {
        let mut head = (f.reliability.to_u8() << 5) & 0xe0;
        if f.split.is_some() {
            head |= 0x10;
        }
        out.push(head);
        let len_off = out.len();
        out.extend_from_slice(&(f.payload.len() as u16).to_be_bytes());
        if let Some(idx) = f.reliable_index {
            out.extend_from_slice(&idx.to_le_bytes()[..3]);
        }
        if let (Some(ch), Some(idx)) = (f.order_channel, f.order_index) {
            out.push(ch);
            out.extend_from_slice(&idx.to_le_bytes()[..3]);
        }
        if let Some(s) = &f.split {
            out.extend_from_slice(&s.count.to_be_bytes());
            out.extend_from_slice(&s.id.to_be_bytes());
            out.extend_from_slice(&s.index.to_be_bytes());
        }
        out.extend_from_slice(&f.payload);
        let _ = len_off;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddrV4;

    #[test]
    fn ping_pong_roundtrip() {
        let ping = build_unconnected_ping(1_700_000_000_000, 0x2F12A47B9E5D3C10);
        assert_eq!(ping[0], UNCONNECTED_PING);
        assert_eq!(ping.len(), 33);

        // Build a pong exactly the way real servers put it on the wire.
        let motd = "MCPE;Survival World;2225;1.26.66;12;20;1234;Lobby;Survival;1;19132;";
        let pong = build_unconnected_pong(1_700_000_000_123, 0x1122334455667788, motd);

        let parsed = parse_unconnected_pong(&pong).unwrap();
        assert_eq!(parsed.time_ms, 1_700_000_000_123);
        assert_eq!(parsed.server_guid, 0x1122334455667788);
        assert_eq!(parsed.motd, motd);

        let info = pong_info(&pong).unwrap();
        assert_eq!(info.name, "Survival World");
        assert_eq!(info.players, 12);
        assert_eq!(info.max_players, 20);
        assert_eq!(info.version, "1.26.66");
        assert_eq!(info.port_v4, Some(19132));

        // A pong with a truncated length prefix must be rejected, not
        // mis-parsed.
        let mut broken = pong.clone();
        broken[33..35].copy_from_slice(&u16::MAX.to_be_bytes());
        assert!(parse_unconnected_pong(&broken).is_err());
    }

    #[test]
    fn mcpe_string_lenient() {
        let info = parse_mcpe_string("MCPE;My;Server;;0;5;;motd;Survival;1;19132;");
        assert_eq!(info.name, "My");
        assert_eq!(info.max_players, 5);
        // Non-MCPE strings must not panic.
        let other = parse_mcpe_string("Some other banner");
        assert_eq!(other.name, "");
    }

    #[test]
    fn open_connection_handshake_roundtrip() {
        let req1 = build_open_conn_req1(1400);
        assert_eq!(req1[0], OPEN_CONN_REQ_1);
        assert_eq!(req1[17], RAKNET_PROTOCOL);
        assert_eq!(req1.len(), 1400);

        let reply1 = {
            let mut b = Vec::new();
            b.push(OPEN_CONN_REPLY_1);
            b.extend_from_slice(&MAGIC);
            b.push(0);
            b.extend_from_slice(&99i64.to_be_bytes());
            b.extend_from_slice(&1400u16.to_be_bytes());
            b
        };
        let r1 = parse_open_conn_reply1(&reply1).unwrap();
        assert_eq!(r1.mtu, 1400);
        assert_eq!(r1.server_guid, 99);

        let server = SocketAddr::from(SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 7), 19132));
        let req2 = build_open_conn_req2(server, 1400, 42);
        assert_eq!(req2[0], OPEN_CONN_REQ_2);
        // Decode the address we just wrote.
        let (addr, off) = parse_addr(&req2[17..]).unwrap();
        assert_eq!(addr, server);
        assert_eq!(u16::from_be_bytes(req2[17 + off..17 + off + 2].try_into().unwrap()), 1400);

        let reply2 = {
            let mut b = Vec::new();
            b.push(OPEN_CONN_REPLY_2);
            b.extend_from_slice(&MAGIC);
            b.extend_from_slice(&7i64.to_be_bytes());
            b.extend_from_slice(&1400u16.to_be_bytes());
            b.push(0);
            b
        };
        let r2 = parse_open_conn_reply2(&reply2).unwrap();
        assert_eq!(r2.server_guid, 7);
        assert_eq!(r2.mtu, 1400);
    }

    #[test]
    fn frames_roundtrip() {
        let frames = vec![
            Frame {
                reliability: Reliability::ReliableOrdered,
                reliable_index: Some(3),
                order_channel: Some(0),
                order_index: Some(7),
                split: None,
                payload: b"hello bedrock".to_vec(),
            },
            Frame {
                reliability: Reliability::Unreliable,
                reliable_index: None,
                order_channel: None,
                order_index: None,
                split: Some(SplitInfo { count: 2, id: 9, index: 0 }),
                payload: vec![0u8; 1400],
            },
        ];
        let bytes = encode_frames(1234, &frames);
        let (seq, parsed) = parse_frames(&bytes).unwrap();
        assert_eq!(seq, 1234);
        assert_eq!(parsed, frames);
    }

    #[test]
    fn frames_reject_non_datagram() {
        assert!(parse_frames(&[0x00, 0x01]).is_err());
        assert!(parse_frames(&[]).is_err());
    }
}
