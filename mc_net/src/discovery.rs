//! Async (tokio) server discovery and pings.
//!
//! Bedrock LAN discovery: an unconnected RakNet ping is multicast to the
//! Bedrock LAN group and broadcast; every server answers with a pong whose
//! payload carries the `MCPE;…` MOTD string (name, players, version, port).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;

use crate::raknet::{
    build_open_conn_req1, build_open_conn_req2, build_unconnected_ping, now_ms,
    parse_open_conn_reply1, parse_open_conn_reply2, parse_unconnected_pong, pong_info, ConnReply1,
    ConnReply2, McpeInfo, Pong,
};

/// Bedrock LAN multicast group (where MCPE clients send their LAN ping).
pub const LAN_MULTICAST: &str = "224.0.2.60:19132";
/// LAN broadcast fallback for networks where multicast is filtered.
pub const LAN_BROADCAST: &str = "255.255.255.255:19132";

#[derive(Debug, Clone)]
pub struct LanServer {
    pub addr: SocketAddr,
    /// The address the server advertises for direct connections (from the
    /// MOTD), when present — usually `ip:port_v4`.
    pub advertised: Option<SocketAddr>,
    pub info: McpeInfo,
    pub seen_ms: u64,
}

fn client_guid() -> u64 {
    // Stable-per-process pseudo guid (RakNet servers echo/ignore it).
    use std::sync::atomic::{AtomicU64, Ordering};
    static GUID: AtomicU64 = AtomicU64::new(0);
    let v = GUID.load(Ordering::Relaxed);
    if v == 0 {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15)
            | 1;
        GUID.compare_exchange(0, seed, Ordering::Relaxed, Ordering::Relaxed).unwrap_or(seed)
    } else {
        v
    }
}

/// Sends unconnected pings to `targets` and collects pongs until `timeout`.
/// Deduplicates by responding server address.
pub async fn scan_targets(targets: &[SocketAddr], timeout: Duration) -> Vec<LanServer> {
    let sock = match UdpSocket::bind("0.0.0.0:0").await {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };
    let _ = sock.set_broadcast(true);
    let ping = build_unconnected_ping(now_ms(), client_guid());
    for t in targets {
        let _ = sock.send_to(&ping, t).await;
    }

    let deadline = Instant::now() + timeout;
    let mut seen: HashMap<SocketAddr, LanServer> = HashMap::new();
    let mut buf = [0u8; 2048];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                let payload = &buf[..n];
                if payload.first() != Some(&crate::raknet::UNCONNECTED_PONG) {
                    continue;
                }
                let Ok(_pong) = parse_unconnected_pong(payload) else { continue };
                let Some(info) = pong_info(payload) else { continue };
                let advertised = info.port_v4.and_then(|p| {
                    match from.ip() {
                        std::net::IpAddr::V4(ip) => Some(SocketAddr::from((ip, p))),
                        _ => None,
                    }
                });
                seen.entry(from).or_insert(LanServer {
                    addr: from,
                    advertised,
                    info,
                    seen_ms: now_ms() as u64,
                });
            }
            Ok(Err(_)) => break,
            Err(_) => break, // timeout for this recv == overall deadline reached
        }
    }
    let mut list: Vec<LanServer> = seen.into_values().collect();
    list.sort_by(|a, b| a.info.name.cmp(&b.info.name));
    list
}

/// The production LAN scan: multicast + broadcast to the Bedrock group.
pub async fn scan_lan(timeout: Duration) -> Vec<LanServer> {
    let targets: Vec<SocketAddr> = [LAN_MULTICAST, LAN_BROADCAST]
        .iter()
        .filter_map(|s| s.parse().ok())
        .collect();
    scan_targets(&targets, timeout).await
}

/// Result of a real server ping: measured round-trip time plus the
/// parsed pong/MOTD.
#[derive(Debug)]
pub struct Ping {
    pub rtt_ms: u64,
    pub pong: Pong,
    pub info: Option<McpeInfo>,
}

/// Single-server ping: real RakNet unconnected ping with a hard timeout.
///
/// Tolerant by design: unrelated datagrams and malformed pongs never abort
/// the probe — they are recorded so the final error says exactly what was
/// seen (a silent "no reply" is useless for diagnosing connectivity).
pub async fn ping_server(addr: SocketAddr, timeout: Duration) -> Result<Ping, String> {
    let sock = UdpSocket::bind(if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" })
        .await
        .map_err(|e| format!("bind: {e}"))?;
    let ping = build_unconnected_ping(now_ms(), client_guid());
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + timeout;

    sock.send_to(&ping, addr)
        .await
        .map_err(|e| format!("send: {e}"))?;
    let mut sent = Instant::now();
    let mut sends = 1u32;
    let mut other: Option<(usize, u8)> = None; // (len, first byte) of foreign traffic
    let mut parse_err: Option<String> = None;

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let detail = if let Some(err) = parse_err {
                err
            } else if let Some((len, b)) = other {
                format!("got a {len}-byte datagram instead (first byte 0x{b:02x})")
            } else {
                "no reply — the packet may be blocked by the network".to_string()
            };
            return Err(format!("no pong from {addr}: {detail}"));
        }
        let window = remaining.div_f64(3.0).max(Duration::from_millis(250)).min(remaining);
        match tokio::time::timeout(window, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _from))) => {
                let payload = &buf[..n];
                if payload.first() != Some(&crate::raknet::UNCONNECTED_PONG) {
                    // Foreign traffic: remember it, keep waiting for a pong.
                    other = Some((n, payload.first().copied().unwrap_or(0)));
                    continue;
                }
                match parse_unconnected_pong(payload) {
                    Ok(pong) => {
                        let rtt_ms = sent.elapsed().as_millis() as u64;
                        return Ok(Ping {
                            rtt_ms,
                            pong,
                            info: pong_info(payload),
                        });
                    }
                    Err(e) => {
                        // Malformed pong: record it and keep listening — a
                        // later valid reply still wins.
                        parse_err = Some(format!("malformed pong ({e})"));
                        continue;
                    }
                }
            }
            Ok(Err(e)) => return Err(format!("recv: {e}")),
            Err(_) => {
                // Receive window elapsed: resend while the budget lasts.
                if sends >= 3 {
                    continue; // loop head builds the final diagnostic error
                }
                sends += 1;
                if let Err(e) = sock.send_to(&ping, addr).await {
                    return Err(format!("send: {e}"));
                }
                sent = Instant::now();
            }
        }
    }
}

/// A full RakNet open-connection handshake probe (request1 → reply1 →
/// request2 → reply2) — proves the server accepts real connections, not
/// just pings, and negotiates the MTU.
pub async fn connect_probe(addr: SocketAddr, timeout: Duration) -> Result<ConnReply2, String> {
    let sock = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("bind: {e}"))?;
    let guid = client_guid();
    let mtu = 1400u16;
    let req1 = build_open_conn_req1(mtu);
    let mut buf = [0u8; 2048];
    let deadline = Instant::now() + timeout;

    sock.send_to(&req1, addr).await.map_err(|e| format!("send: {e}"))?;
    let reply1: ConnReply1 = loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("no reply1 (server did not accept the connection)".into());
        }
        match tokio::time::timeout(remaining, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Ok(r) = parse_open_conn_reply1(&buf[..n]) {
                    break r;
                }
            }
            Ok(Err(e)) => return Err(format!("recv: {e}")),
            Err(_) => return Err("no reply1 (timeout)".into()),
        }
    };

    let negotiated = reply1.mtu.min(mtu).max(576);
    let req2 = build_open_conn_req2(addr, negotiated, guid);
    sock.send_to(&req2, addr).await.map_err(|e| format!("send: {e}"))?;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("no reply2 (connection refused)".into());
        }
        match tokio::time::timeout(remaining, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Ok(r) = parse_open_conn_reply2(&buf[..n]) {
                    return Ok(r);
                }
            }
            Ok(Err(e)) => return Err(format!("recv: {e}")),
            Err(_) => return Err("no reply2 (timeout)".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raknet::UNCONNECTED_PONG;
    use std::net::{Ipv4Addr, SocketAddrV4};

    /// Spawns a local UDP "server" that answers pings with a real pong —
    /// an integration test over actual sockets (no mocked networking).
    async fn fake_bedrock_server() -> SocketAddr {
        let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = sock.local_addr().unwrap();
        tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            loop {
                let Ok((n, from)) = sock.recv_from(&mut buf).await else { break };
                if n >= 33 && buf[0] == crate::raknet::UNCONNECTED_PING {
                    let echo = i64::from_be_bytes(buf[1..9].try_into().unwrap());
                    let pong = crate::raknet::build_unconnected_pong(
                        echo,
                        0xAB,
                        "MCPE;LAN Test;2225;1.26.66;3;10;999;sub;Survival;1;19132;",
                    );
                    let _ = sock.send_to(&pong, from).await;
                }
            }
        });
        addr
    }

    #[tokio::test]
    async fn discovery_over_real_socket() {
        let server = fake_bedrock_server().await;
        let found = scan_targets(&[server], Duration::from_millis(700)).await;
        assert_eq!(found.len(), 1, "expected exactly one discovered server");
        assert_eq!(found[0].info.name, "LAN Test");
        assert_eq!(found[0].info.players, 3);
        assert_eq!(found[0].info.max_players, 10);
        assert_eq!(found[0].advertised.map(|a| a.port()), Some(19132));
    }

    #[tokio::test]
    async fn ping_over_real_socket() {
        let server = fake_bedrock_server().await;
        let ping = ping_server(server, Duration::from_millis(800)).await.unwrap();
        assert_eq!(ping.pong.server_guid, 0xAB);
        let info = ping.info.expect("motd");
        assert_eq!(info.name, "LAN Test");
        assert!(ping.rtt_ms < 800, "rtt must be measured, got {}", ping.rtt_ms);
    }

    /// Real-internet probe (env-gated so CI stays deterministic): pings
    /// public Bedrock servers and asserts a *parsed* MOTD comes back —
    /// this is the end-to-end proof that pings reach and parse real
    /// servers. Enable with `MC_NET_REAL_PROBE=1`.
    #[tokio::test]
    async fn real_server_probe() {
        if std::env::var("MC_NET_REAL_PROBE").ok().as_deref() != Some("1") {
            eprintln!("real_server_probe: skipped (set MC_NET_REAL_PROBE=1)");
            return;
        }
        for host in ["play.cubecraft.net", "play.hivebedrock.network"] {
            let addr = tokio::net::lookup_host((host, 19132u16))
                .await
                .ok()
                .and_then(|mut it| it.next())
                .unwrap_or_else(|| panic!("{host}: DNS resolution failed"));
            let ping = ping_server(addr, Duration::from_secs(5))
                .await
                .unwrap_or_else(|e| panic!("{host}: {e}"));
            let info = ping
                .info
                .as_ref()
                .unwrap_or_else(|| panic!("{host}: pong without MCPE MOTD"));
            eprintln!(
                "{host}: {} ms — {} ({}/{}) protocol {}",
                ping.rtt_ms, info.name, info.players, info.max_players, info.protocol
            );
            assert!(!info.name.is_empty(), "{host}: empty MOTD name");
        }
    }

    #[tokio::test]
    async fn ping_timeout_is_honest() {
        // Unused port on loopback: no listener, must fail with a timeout.
        let addr = SocketAddr::from(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 9));
        let err = ping_server(addr, Duration::from_millis(500)).await;
        assert!(err.is_err(), "ping must not invent a reply");
    }
}
