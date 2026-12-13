//! Protocol constants for Minecraft Bedrock 1.26.66 (protocol 2225).

/// Target Minecraft Bedrock version this client is built for.
pub const MINECRAFT_VERSION: &str = "1.26.66.1";

/// RakNet protocol number advertised by Minecraft 1.26.66.
pub const PROTOCOL_VERSION: u32 = 2225;

/// Default Bedrock UDP port on both ends.
pub const DEFAULT_PORT: u16 = 19132;

/// RakNet unconnected ping (0x01) / pong (0x1c).
pub const RAKNET_UNCONNECTED_PING: u8 = 0x01;
pub const RAKNET_UNCONNECTED_PONG: u8 = 0x1c;

/// Well-known RakNet magic bytes present in ping/pong packets.
pub const RAKNET_MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];

/// MOTD name the relay advertises as a LAN game while it runs.
pub const RELAY_MOTD_NAME: &str = "BedrockRelay";

/// Fixed server GUID the relay advertises with (stable across restarts so
/// clients can deduplicate).
pub const RELAY_SERVER_GUID: u64 = 0x524E4B00_0000_0001;

/// Lan multicast group Bedrock clients ping for LAN worlds.
pub const LAN_MULTICAST_GROUP: [u8; 4] = [224, 0, 2, 60];

/// Detects an unconnected ping (0x01/0x02 with RakNet magic) and returns
/// the echoed time, or `None` for anything else.
pub fn parse_lan_ping(payload: &[u8]) -> Option<i64> {
    //25 bytes = type + time + magic (client guid optional — some
    // implementations omit it); the magic and type checks below still
    // guarantee this is really an unconnected ping.
    if payload.len() < 25 {
        return None;
    }
    if payload[0] != RAKNET_UNCONNECTED_PING && payload[0] != 0x02 {
        return None;
    }
    if payload[9..25] != RAKNET_MAGIC {
        return None;
    }
    Some(i64::from_be_bytes(payload[1..9].try_into().ok()?))
}

/// Builds the unconnected pong that makes Minecraft list this relay under
/// Friends → LAN Games: `0x1c | time | guid | MAGIC | len | MCPE;…`.
///
/// `protocol` and `version` are the target Minecraft version's protocol
/// number and version string, so the advertised LAN card matches the
/// installed game instead of always reporting 1.26.66.1.
///
/// The wire layout (guid before magic, big-endian length-prefixed string)
/// is the real RakNet/Bedrock format, verified against pmmp/RakLib,
/// CloudburstMC/Network and go-raknet.
pub fn build_lan_pong(echo_time: i64, game_port: u16, protocol: u32, version: &str) -> Vec<u8> {
    let motd = format!(
        "MCPE;{RELAY_MOTD_NAME};{protocol};{version};0;10;{};Relay;Survival;1;{game_port};",
        RELAY_SERVER_GUID
    );
    let mut out = Vec::with_capacity(35 + motd.len());
    out.push(RAKNET_UNCONNECTED_PONG);
    out.extend_from_slice(&echo_time.to_be_bytes());
    out.extend_from_slice(&RELAY_SERVER_GUID.to_be_bytes());
    out.extend_from_slice(&RAKNET_MAGIC);
    out.extend_from_slice(&(motd.len() as u16).to_be_bytes());
    out.extend_from_slice(motd.as_bytes());
    out
}

/// Minecraft versions this relay can advertise. Only these two are
/// supported, per the client's requirement.
pub const SUPPORTED_VERSIONS: &[&str] = &["1.21.111.1", "1.26.66.1"];

/// Protocol number for a supported Minecraft version string.
pub fn protocol_for(version: &str) -> u32 {
    match version {
        "1.21.111.1" => 844,
        _ => 2225,
    }
}

/// Parses the Bedrock status string carried by a RakNet pong:
/// `MCPE;motd;protocol;version;online;max;guid;sub-motd;...`
pub fn parse_pong_status(payload: &[u8]) -> Option<(String, String)> {
    // Layout: [0x1c][ping time i64][server guid i64][magic16][len u16][string]
    if payload.len() < 1 + 8 + 8 + 16 + 2 {
        return None;
    }
    if payload[0] != RAKNET_UNCONNECTED_PONG {
        return None;
    }
    let len_offset = 1 + 8 + 8 + 16;
    let len = u16::from_be_bytes([payload[len_offset], payload[len_offset + 1]]) as usize;
    let start = len_offset + 2;
    if payload.len() < start + len {
        return None;
    }
    let text = std::str::from_utf8(&payload[start..start + len]).ok()?;
    let parts: Vec<&str> = text.split(';').collect();
    if parts.len() < 4 {
        return Some((String::new(), text.to_string()));
    }
    let motd = parts[1].to_string();
    let version = parts[3].to_string();
    Some((motd, version))
}
