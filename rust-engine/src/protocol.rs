//! Protocol constants for Minecraft Bedrock 1.26.66 (protocol 2225).

/// The Minecraft version string reported to peers and shown in the UI.
pub const MINECRAFT_VERSION: &str = "1.26.66.1";

/// RakNet protocol number advertised by Minecraft 1.26.66.
pub const PROTOCOL_VERSION: u32 = 2225;

/// Default Bedrock server port.
pub const DEFAULT_PORT: u16 = 19132;

/// Relay MOTD name.
pub const RELAY_MOTD_NAME: &str = "BedrockRelay";

/// LAN multicast group.
pub const LAN_MULTICAST_GROUP: [u8; 4] = [224, 0, 2, 60];
