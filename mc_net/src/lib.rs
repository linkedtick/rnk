//! RakNet/Bedrock networking primitives for the Bedrock Relay Client:
//! wire codec ([`raknet`]) and tokio-based LAN discovery / pings /
//! connection probes ([`discovery`]).

pub mod discovery;
pub mod raknet;

pub use discovery::{connect_probe, ping_server, scan_lan, scan_targets, LanServer, Ping, LAN_MULTICAST};
pub use raknet::{McpeInfo, Pong};
