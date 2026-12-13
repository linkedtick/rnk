//! The relay engine: a real UDP forwarder between the local Minecraft client
//! and an upstream Bedrock server.
//!
//! State machine: Idle -> Starting -> Running -> Stopping -> Idle, with an
//! Error state for bind/DNS/thread failures. Counters and state are shared
//! with the JNI layer through [`RelayEngine::status`].

use std::collections::HashSet;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::logging::{logs, now_ms};
use crate::nethernet;
use crate::protocol;

/// Workers wake at most this often while idle, which bounds stop latency
/// (stop() joins the threads) without measurable cost during traffic —
/// the timeout never sits on the forwarding path of an active session.
const READ_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_PACKET: usize = 65_507;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EngineState {
    #[default]
    Idle,
    Starting,
    Running,
    Stopping,
    Error,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub state: EngineState,
    pub server: String,
    pub server_port: u16,
    pub local_port: u16,
    pub peers: usize,
    pub packets_in: u64,
    pub packets_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub uptime_ms: u64,
    /// Someone is bound to the Bedrock LAN port (:19132) and answering
    /// discovery pings — required for Friends → LAN Games to list us.
    pub lan_port_bound: bool,
    /// The Wi-Fi multicast group (224.0.2.60) was joined successfully.
    pub lan_multicast_joined: bool,
    /// Unconnected LAN pings answered since the relay started.
    pub lan_pings_rx: u64,
    /// Post-start LAN self-test result (multicast, broadcast).
    pub lan_self_test: Option<(bool, bool)>,
    /// NetherNet discovery requests answered (UDP 7551).
    pub nether_requests: u64,
    pub error: Option<String>,
}

/// State that changes infrequently (startup/teardown and client-set
/// membership) — guarded by the mutex.
#[derive(Default)]
struct Core {
    state: EngineState,
    server: String,
    server_port: u16,
    local_port: u16,
    started_at: Option<Instant>,
    clients: HashSet<SocketAddr>,
    error: Option<String>,
    /// Modules: suppress LAN pong replies (received pings are still
    /// counted) — defaults to false = advertising on.
    lan_suppressed: bool,
    /// Modules: log every answered LAN ping with its source address.
    ping_log: bool,
    /// Post-start loopback self-test: (multicast ok, broadcast ok) once
    /// run; `None` while pending (or when advertising is disabled).
    lan_self_test: Option<(bool, bool)>,
    lan_port_bound: bool,
    lan_multicast_joined: bool,
}

/// Binds the NetherNet discovery responder on UDP 7551 with port sharing
/// enabled: Minecraft itself holds 7551 while it runs, and broadcast
/// datagrams are delivered to every socket sharing the port.
fn bind_discovery_socket() -> Option<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let _ = socket.set_reuse_address(true);
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);
    let addr = std::net::SocketAddr::from(std::net::SocketAddrV4::new(
        std::net::Ipv4Addr::UNSPECIFIED,
        7551,
    ));
    socket.bind(&addr.into()).ok()?;
    socket.set_broadcast(true).ok()?;
    let std_sock: std::net::UdpSocket = socket.into();
    std_sock
        .set_read_timeout(Some(Duration::from_millis(200)))
        .ok()?;
    Some(std_sock)
}

/// Sends one unconnected ping to `target` and waits briefly for a pong —
/// the post-start LAN self-test's probe (same packet Minecraft's Friends
/// list sends, from this device, through this device's own loopback).
fn lan_self_probe(target: SocketAddr) -> bool {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
        return false;
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(700)));
    let mut ping = Vec::with_capacity(33);
    ping.push(protocol::RAKNET_UNCONNECTED_PING);
    ping.extend_from_slice(&(now_ms() as i64).to_be_bytes());
    ping.extend_from_slice(&protocol::RAKNET_MAGIC);
    // Marker guid: lets Thread C recognize (and skip logging) this probe.
    ping.extend_from_slice(&(0x5E1F_00D0_C0FF_EE01u64 as i64).to_be_bytes());
    if sock.send_to(&ping, target).is_err() {
        return false;
    }
    let mut buf = [0u8; 2048];
    loop {
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                if n > 0 && buf[0] == protocol::RAKNET_UNCONNECTED_PONG {
                    return true;
                }
            }
            Err(_) => return false,
        }
    }
}

/// Source IPv4 of the default route (no packet is sent — UDP `connect`
/// only resolves the routing entry). Used to join the LAN multicast group
/// on the same interface Minecraft's discovery packets leave through.
fn default_route_local_ipv4() -> Option<Ipv4Addr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("1.1.1.1:80").ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(v4) if !v4.ip().is_unspecified() => Some(*v4.ip()),
        _ => None,
    }
}

/// Per-packet counters and the last client, updated with relaxed atomics.
///
/// The forwarding threads never contend on the state mutex on the hot
/// path: counters are plain `fetch_add`s, and a single-client session
/// (the normal case) only touches the mutex when the client changes.
struct Counters {
    packets_in: AtomicU64,
    bytes_in: AtomicU64,
    packets_out: AtomicU64,
    bytes_out: AtomicU64,
    /// Last client packed as `ip << 16 | port` (0 = none). The local
    /// listener is IPv4-only, so only IPv4 peers can appear here.
    last_v4: AtomicU64,
    /// Unconnected LAN pings answered (both listeners) — surfaced in the
    /// Dashboard status so an empty Minecraft LAN list is diagnosable.
    lan_pings_rx: AtomicU64,
    /// First real LAN ping after start is logged unconditionally (raw
    /// bytes included) — proves whether Minecraft's query arrived.
    lan_first_logged: AtomicBool,
    /// A rejected ping-shaped or foreign datagram on the LAN port was
    /// logged once — surfaces packets we cannot answer.
    lan_foreign_logged: AtomicBool,
    /// NetherNet discovery requests (UDP 7551) answered with a world
    /// card — how current Minecraft clients list the relay.
    nether_requests: AtomicU64,
}

impl Default for Counters {
    fn default() -> Self {
        Counters {
            packets_in: AtomicU64::new(0),
            bytes_in: AtomicU64::new(0),
            packets_out: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            last_v4: AtomicU64::new(0),
            lan_pings_rx: AtomicU64::new(0),
            lan_first_logged: AtomicBool::new(false),
            lan_foreign_logged: AtomicBool::new(false),
            nether_requests: AtomicU64::new(0),
        }
    }
}

fn pack_v4(addr: SocketAddr) -> Option<u64> {
    match addr {
        SocketAddr::V4(v4) => Some(((u32::from(*v4.ip()) as u64) << 16) | v4.port() as u64),
        SocketAddr::V6(_) => None,
    }
}

fn unpack_v4(packed: u64) -> SocketAddr {
    SocketAddr::from((
        Ipv4Addr::from((packed >> 16) as u32),
        (packed & 0xFFFF) as u16,
    ))
}

pub struct RelayEngine {
    core: Arc<Mutex<Core>>,
    counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Default for RelayEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl RelayEngine {
    pub fn new() -> Self {
        RelayEngine {
            core: Arc::new(Mutex::new(Core::default())),
            counters: Arc::new(Counters::default()),
            stop: Arc::new(AtomicBool::new(true)),
            threads: Mutex::new(Vec::new()),
        }
    }

    pub fn status(&self) -> Snapshot {
        let guard = match self.core.lock() {
            Ok(g) => g,
            Err(_) => {
                return Snapshot {
                    state: EngineState::Error,
                    server: String::new(),
                    server_port: 0,
                    local_port: 0,
                    peers: 0,
                    packets_in: self.counters.packets_in.load(Ordering::Relaxed),
                    packets_out: self.counters.packets_out.load(Ordering::Relaxed),
                    bytes_in: self.counters.bytes_in.load(Ordering::Relaxed),
                    bytes_out: self.counters.bytes_out.load(Ordering::Relaxed),
                    uptime_ms: 0,
                    lan_port_bound: false,
                    lan_multicast_joined: false,
                    lan_pings_rx: self.counters.lan_pings_rx.load(Ordering::Relaxed),
                    lan_self_test: None,
                    nether_requests: self.counters.nether_requests.load(Ordering::Relaxed),
                    error: Some("engine state poisoned".into()),
                }
            }
        };
        Snapshot {
            state: guard.state,
            server: guard.server.clone(),
            server_port: guard.server_port,
            local_port: guard.local_port,
            peers: guard.clients.len(),
            packets_in: self.counters.packets_in.load(Ordering::Relaxed),
            packets_out: self.counters.packets_out.load(Ordering::Relaxed),
            bytes_in: self.counters.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.counters.bytes_out.load(Ordering::Relaxed),
            uptime_ms: guard
                .started_at
                .map(|t| t.elapsed().as_millis() as u64)
                .unwrap_or(0),
            lan_port_bound: guard.lan_port_bound,
            lan_multicast_joined: guard.lan_multicast_joined,
            lan_pings_rx: self.counters.lan_pings_rx.load(Ordering::Relaxed),
            lan_self_test: guard.lan_self_test,
            nether_requests: self.counters.nether_requests.load(Ordering::Relaxed),
            error: guard.error.clone(),
        }
    }

    /// Modules: configure LAN advertising + ping logging for the next
    /// `start()` (read once at start and captured by the worker threads).
    pub fn set_lan_options(&self, advertise: bool, ping_log: bool) {
        if let Ok(mut guard) = self.core.lock() {
            guard.lan_suppressed = !advertise;
            guard.ping_log = ping_log;
        }
    }

    /// Starts the relay: binds 0.0.0.0:local_port (reachable from the
    /// same-device Minecraft client via the LAN address) and forwards every
    /// datagram to `host:port`, returning replies to the sending client.
    /// While running it also answers RakNet LAN pings so Minecraft's
    /// Friends → LAN Games list shows this relay.
    pub fn start(&self, host: &str, port: u16, local_port: u16, mc_version: &str) -> Result<(), String> {
        let mc_version = if mc_version.is_empty() {
            protocol::MINECRAFT_VERSION
        } else {
            mc_version
        };
        let mc_protocol = protocol::protocol_for(mc_version);
        // Resolve the upstream address first — a DNS failure must not bind.
        let upstream_addr = {
            let target = format!("{}:{}", host, port);
            target
                .to_socket_addrs()
                .map_err(|e| format!("cannot resolve {}: {}", host, e))?
                .next()
                .ok_or_else(|| format!("no addresses found for {}", host))?
        };

        let local = UdpSocket::bind(("0.0.0.0", local_port))
            .map_err(|e| format!("cannot bind :{}: {}", local_port, e))?;
        local
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|e| format!("socket config failed: {}", e))?;

        let upstream = UdpSocket::bind(("0.0.0.0", 0))
            .map_err(|e| format!("cannot open upstream socket: {}", e))?;
        upstream
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|e| format!("socket config failed: {}", e))?;

        {
            let mut guard = self
                .core
                .lock()
                .map_err(|_| "engine state poisoned".to_string())?;
            if guard.state == EngineState::Running || guard.state == EngineState::Starting {
                return Err("relay is already running".into());
            }
            guard.state = EngineState::Starting;
            guard.error = None;
            guard.lan_port_bound = false;
            guard.lan_multicast_joined = false;
            guard.server = host.to_string();
            guard.server_port = port;
            guard.local_port = local_port;
            guard.started_at = None;
            guard.clients.clear();
        }
        self.counters.packets_in.store(0, Ordering::Relaxed);
        self.counters.bytes_in.store(0, Ordering::Relaxed);
        self.counters.packets_out.store(0, Ordering::Relaxed);
        self.counters.bytes_out.store(0, Ordering::Relaxed);
        self.counters.last_v4.store(0, Ordering::Relaxed);
        self.counters.lan_pings_rx.store(0, Ordering::Relaxed);
        self.counters.lan_first_logged.store(false, Ordering::Relaxed);
        self.counters.lan_foreign_logged.store(false, Ordering::Relaxed);
        self.counters.nether_requests.store(0, Ordering::Relaxed);

        self.stop.store(false, Ordering::SeqCst);

        // Module options chosen by the GUI (set_lan_options) — captured
        // once here so the worker threads hold plain bools.
        let (lan_suppressed, ping_log) = match self.core.lock() {
            Ok(g) => (g.lan_suppressed, g.ping_log),
            Err(_) => (false, false),
        };

        // LAN discovery must be established SYNCHRONOUSLY so the status
        // snapshot tells the truth the moment the engine reports Running:
        // whichever socket owns :19132 also joins Bedrock's multicast
        // group (a socket bound to the port without joining the group
        // never sees multicast pings — broadcast only).
        let mut lan_port_bound = local_port == protocol::DEFAULT_PORT;
        let mut lan_multicast_joined = false;
        // Join on the UNSPECIFIED interface (kernel's multicast default)
        // AND on the default-route interface: on Android the two can differ
        // (Wi-Fi vs cellular modem), and Minecraft's discovery packets only
        // loop back through the interface they egress on — membership on
        // the wrong interface never sees them.
        let join_group = |sock: &UdpSocket| -> bool {
            let group = Ipv4Addr::from(protocol::LAN_MULTICAST_GROUP);
            let mut ok = sock
                .join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)
                .is_ok();
            if let Some(iface) = default_route_local_ipv4() {
                match sock.join_multicast_v4(&group, &iface) {
                    Ok(()) => ok = true,
                    Err(e) => logs().push(
                        "warn",
                        "relay",
                        format!("LAN multicast join on {iface} failed ({e})"),
                    ),
                }
            }
            ok
        };
        if local_port == protocol::DEFAULT_PORT {
            if join_group(&local) {
                lan_multicast_joined = true;
                logs().push(
                    "info",
                    "relay",
                    format!("LAN multicast group joined on :{local_port} (game port)"),
                );
            } else {
                logs().push(
                    "warn",
                    "relay",
                    "LAN multicast join failed; broadcast pings still answered",
                );
            }
        }
        let mut lan_sock: Option<UdpSocket> = None;
        if local_port != protocol::DEFAULT_PORT {
            match UdpSocket::bind(("0.0.0.0", protocol::DEFAULT_PORT)) {
                Ok(sock) => {
                    let _ = sock.set_read_timeout(Some(READ_TIMEOUT));
                    if join_group(&sock) {
                        lan_multicast_joined = true;
                    } else {
                        logs().push(
                            "warn",
                            "relay",
                            "LAN multicast join failed; broadcast pings still answered",
                        );
                    }
                    lan_port_bound = true;
                    logs().push(
                        "info",
                        "relay",
                        format!(
                            "LAN advertisement on :{} → local :{local_port} ({})",
                            protocol::DEFAULT_PORT,
                            protocol::RELAY_MOTD_NAME
                        ),
                    );
                    lan_sock = Some(sock);
                }
                Err(e) => logs().push(
                    "warn",
                    "relay",
                    format!(
                        "LAN advertisement unavailable (cannot bind :{}: {e})",
                        protocol::DEFAULT_PORT
                    ),
                ),
            }
        }

        let local = Arc::new(local);
        let upstream = Arc::new(upstream);

        // Thread A: Minecraft -> upstream.
        let stop_a = Arc::clone(&self.stop);
        let core_a = Arc::clone(&self.core);
        let counters_a = Arc::clone(&self.counters);
        let lan_suppressed_a = lan_suppressed;
        let ping_log_a = ping_log;
        let mc_protocol_a = mc_protocol;
        let mc_version_a = mc_version.to_string();
        let local_a = Arc::clone(&local);
        let upstream_a = Arc::clone(&upstream);
        let client_to_upstream = thread::Builder::new()
            .name("relay-c2s".into())
            .spawn(move || {
                let mut buf = vec![0u8; MAX_PACKET];
                while !stop_a.load(Ordering::Relaxed) {
                    match local_a.recv_from(&mut buf) {
                        Ok((n, from)) => {
                            // RakNet LAN ping → advertise ourselves (the
                            // local listener doubles as the LAN responder
                            // when it owns port19132).
                            if let Some(echo) = protocol::parse_lan_ping(&buf[..n]) {
                                counters_a
                                    .lan_pings_rx
                                    .fetch_add(1, Ordering::Relaxed);
                                if !counters_a
                                    .lan_first_logged
                                    .swap(true, Ordering::Relaxed)
                                {
                                    let hex = buf[..n.min(48)]
                                        .iter()
                                        .map(|b| format!("{b:02x}"))
                                        .collect::<Vec<_>>()
                                        .join(" ");
                                    logs().push(
                                        "info",
                                        "relay",
                                        format!(
                                            "LAN ping received from {from} (local :{local_port}, {n} bytes): {hex}"
                                        ),
                                    );
                                }
                                if ping_log_a {
                                    logs().push(
                                        "info",
                                        "relay",
                                        format!("LAN ping from {from} (local :{local_port})"),
                                    );
                                }
                                if !lan_suppressed_a {
                                    let pong = protocol::build_lan_pong(
                                        echo,
                                        local_port,
                                        mc_protocol_a,
                                        &mc_version_a,
                                    );
                                    let _ = local_a.send_to(&pong, from);
                                }
                                continue;
                            }
                            if upstream_a.send_to(&buf[..n], upstream_addr).is_err() {
                                if let Ok(mut guard) = core_a.lock() {
                                    guard.state = EngineState::Error;
                                    guard.error =
                                        Some(format!("failed to forward {} bytes upstream", n));
                                }
                                logs().push(
                                    "error",
                                    "relay",
                                    format!("upstream send failed for {} bytes", n),
                                );
                                stop_a.store(true, Ordering::SeqCst);
                                break;
                            }
                            // Counters are lock-free; the client set is only
                            // touched when the sender actually changes.
                            counters_a.packets_in.fetch_add(1, Ordering::Relaxed);
                            counters_a.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                            match pack_v4(from) {
                                Some(packed)
                                    if counters_a.last_v4.load(Ordering::Relaxed) == packed => {}
                                Some(packed) => {
                                    if let Ok(mut guard) = core_a.lock() {
                                        guard.clients.insert(from);
                                    }
                                    counters_a.last_v4.store(packed, Ordering::Relaxed);
                                }
                                // Non-IPv4 (cannot occur on the v4-bound
                                // listener, but kept for correctness).
                                None => {
                                    if let Ok(mut guard) = core_a.lock() {
                                        guard.clients.insert(from);
                                    }
                                }
                            }
                        }
                        Err(ref e)
                            if e.kind() == ErrorKind::WouldBlock
                                || e.kind() == ErrorKind::TimedOut => {}
                        Err(ref e) if e.kind() == ErrorKind::Interrupted => {}
                        Err(ref e) => {
                            if stop_a.load(Ordering::Relaxed) {
                                break;
                            }
                            logs().push(
                                "warn",
                                "relay",
                                format!("local socket read error: {}", e),
                            );
                        }
                    }
                }
            })
            .map_err(|e| format!("cannot spawn relay thread: {}", e))?;

        // Thread B: upstream -> Minecraft (last active client).
        let stop_b = Arc::clone(&self.stop);
        let counters_b = Arc::clone(&self.counters);
        let local_b = Arc::clone(&local);
        let upstream_b = Arc::clone(&upstream);
        let upstream_to_client = thread::Builder::new()
            .name("relay-s2c".into())
            .spawn(move || {
                let mut buf = vec![0u8; MAX_PACKET];
                while !stop_b.load(Ordering::Relaxed) {
                    match upstream_b.recv_from(&mut buf) {
                        Ok((n, _from)) => {
                            // Lock-free on the hot path: the last client is
                            // an atomic packed IPv4 address.
                            let packed = counters_b.last_v4.load(Ordering::Relaxed);
                            if packed != 0 {
                                let client = unpack_v4(packed);
                                match local_b.send_to(&buf[..n], client) {
                                    Ok(_) => {
                                        counters_b.packets_out.fetch_add(1, Ordering::Relaxed);
                                        counters_b
                                            .bytes_out
                                            .fetch_add(n as u64, Ordering::Relaxed);
                                    }
                                    Err(_) => {
                                        logs().push(
                                            "debug",
                                            "relay",
                                            format!("could not deliver {} bytes to {}", n, client),
                                        );
                                    }
                                }
                            }
                        }
                        Err(ref e)
                            if e.kind() == ErrorKind::WouldBlock
                                || e.kind() == ErrorKind::TimedOut => {}
                        Err(ref e) if e.kind() == ErrorKind::Interrupted => {}
                        Err(ref e) => {
                            if stop_b.load(Ordering::Relaxed) {
                                break;
                            }
                            logs().push(
                                "warn",
                                "relay",
                                format!("upstream socket read error: {}", e),
                            );
                        }
                    }
                }
            })
            .map_err(|e| format!("cannot spawn relay thread: {}", e))?;

        // Thread C: answers multicast/broadcast unconnected pings on the
        // pre-bound LAN socket with a pong pointing at local_port. The
        // socket was bound + group-joined synchronously in start() so the
        // status snapshot is accurate before Running is reported.
        let mut lan_advertiser: Option<JoinHandle<()>> = None;
        if let Some(sock) = lan_sock {
            let stop_c = Arc::clone(&self.stop);
            let counters_c = Arc::clone(&self.counters);
            let lan_suppressed_c = lan_suppressed;
            let ping_log_c = ping_log;
            let mc_protocol_c = mc_protocol;
            let mc_version_c = mc_version.to_string();
            let game_port = local_port;
            lan_advertiser = thread::Builder::new()
                .name("relay-lan".into())
                .spawn(move || {
                    let mut buf = [0u8; 2048];
                    while !stop_c.load(Ordering::Relaxed) {
                        match sock.recv_from(&mut buf) {
                            Ok((n, from)) => {
                                if let Some(echo) = protocol::parse_lan_ping(&buf[..n]) {
                                    counters_c
                                        .lan_pings_rx
                                        .fetch_add(1, Ordering::Relaxed);
                                    // First non-self ping after start is logged
                                    // unconditionally with its raw bytes — the
                                    // decisive "did Minecraft's discovery query
                                    // arrive" diagnostic (self-test probes carry
                                    // our own marker guid and are skipped).
                                    let is_self = n >= 33
                                        && buf[25..33]
                                            == (0x5E1F_00D0_C0FF_EE01u64 as i64).to_be_bytes();
                                    if !is_self
                                        && !counters_c
                                            .lan_first_logged
                                            .swap(true, Ordering::Relaxed)
                                    {
                                        let hex = buf[..n.min(48)]
                                            .iter()
                                            .map(|b| format!("{b:02x}"))
                                            .collect::<Vec<_>>()
                                            .join(" ");
                                        logs().push(
                                            "info",
                                            "relay",
                                            format!(
                                                "LAN ping received from {from} ({n} bytes): {hex}"
                                            ),
                                        );
                                    }
                                    if ping_log_c {
                                        logs().push(
                                            "info",
                                            "relay",
                                            format!("LAN ping from {from} (:19132)"),
                                        );
                                    }
                                    if !lan_suppressed_c {
                                        let pong = protocol::build_lan_pong(
                                            echo,
                                            game_port,
                                            mc_protocol_c,
                                            &mc_version_c,
                                        );
                                        let _ = sock.send_to(&pong, from);
                                    }
                                } else if !counters_c
                                    .lan_foreign_logged
                                    .swap(true, Ordering::Relaxed)
                                {
                                    // Something talked to :19132 that we could
                                    // not answer — e.g. a client dialing the
                                    // discovery port directly, or a ping with
                                    // the wrong magic/length.
                                    let shape = buf[..n]
                                        .first()
                                        .is_some_and(|b| *b == 0x01 || *b == 0x02);
                                    if shape {
                                        logs().push(
                                            "warn",
                                            "relay",
                                            format!(
                                                "rejected LAN ping from {from} ({n} bytes) — magic/length mismatch"
                                            ),
                                        );
                                    } else {
                                        logs().push(
                                            "info",
                                            "relay",
                                            format!(
                                                "non-ping datagram on :19132 from {from} ({n} bytes, first 0x{:02x}) — not forwarded",
                                                buf[0]
                                            ),
                                        );
                                    }
                                }
                            }
                            Err(ref e)
                                if e.kind() == ErrorKind::WouldBlock
                                    || e.kind() == ErrorKind::TimedOut => {}
                            Err(ref e) if e.kind() == ErrorKind::Interrupted => {}
                            Err(e) => {
                                if !stop_c.load(Ordering::Relaxed) {
                                    logs().push(
                                        "warn",
                                        "relay",
                                        format!("LAN advertisement socket error: {e}"),
                                    );
                                }
                                break;
                            }
                        }
                    }
                })
                .ok();
        }

        // NetherNet discovery responder on UDP 7551 — the only protocol
        // Minecraft 1.26.50+ clients query for Friends → LAN Games (RakNet
        // discovery on 19132 was removed from the client in 26.60, which
        // is why answering :19132 alone never produced a LAN entry).
        let nether_discovery = if lan_suppressed {
            None
        } else {
            match bind_discovery_socket() {
                None => {
                    logs().push(
                        "warn",
                        "relay",
                        "NetherNet discovery: could not bind UDP 7551 (port taken) — current Minecraft will not list this relay",
                    );
                    None
                }
                Some(sock) => {
                    let network_id: u64 = {
                        let t = now_ms() as u64;
                        t.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 0x8000_0000_0000_0000
                    };
                    let server_data = nethernet::build_server_data(
                        mc_protocol as i32,
                        mc_version,
                        &format!("{network_id:016x}"),
                    );
                    let stop_d = Arc::clone(&self.stop);
                    let counters_d = Arc::clone(&self.counters);
                    logs().push(
                        "info",
                        "relay",
                        "NetherNet discovery listening on UDP 7551 (Friends → LAN for Minecraft 1.26.50+)",
                    );
                    thread::Builder::new()
                        .name("nether-discovery".into())
                        .spawn(move || {
                            let mut first_ok = true;
                            let mut first_bad = true;
                            loop {
                                if stop_d.load(Ordering::Relaxed) {
                                    break;
                                }
                                let mut buf = [0u8; 2048];
                                match sock.recv_from(&mut buf) {
                                    Ok((n, from)) => {
                                        if nethernet::parse_request(&buf[..n]).is_some() {
                                            let wire = nethernet::build_response(
                                                network_id,
                                                &server_data,
                                            );
                                            // Broadcast (how vanilla servers
                                            // answer — reaches every socket
                                            // sharing the port, including
                                            // Minecraft's own) plus a unicast
                                            // copy to the asker.
                                            let _ = sock.send_to(&wire, from);
                                            let _ = sock
                                                .send_to(&wire, "255.255.255.255:7551");
                                            counters_d
                                                .nether_requests
                                                .fetch_add(1, Ordering::Relaxed);
                                            if first_ok {
                                                first_ok = false;
                                                logs().push(
                                                    "info",
                                                    "relay",
                                                    format!(
                                                        "NetherNet discovery request from {from} — world card sent"
                                                    ),
                                                );
                                            }
                                        } else if nethernet::packet_id(&buf[..n])
                                            == Some(1)
                                        {
                                            // A response — either our own
                                            // broadcast looped back or another
                                            // server's card. Nothing to do.
                                        } else if first_bad {
                                            first_bad = false;
                                            logs().push(
                                                "warn",
                                                "relay",
                                                format!(
                                                    "non-request datagram on UDP 7551 from {from} ({n} bytes)"
                                                ),
                                            );
                                        }
                                    }
                                    Err(ref e)
                                        if e.kind() == ErrorKind::WouldBlock
                                            || e.kind() == ErrorKind::TimedOut => {}
                                    Err(ref e) if e.kind() == ErrorKind::Interrupted => {}
                                    Err(e) => {
                                        if !stop_d.load(Ordering::Relaxed) {
                                            logs().push(
                                                "warn",
                                                "relay",
                                                format!("NetherNet discovery socket error: {e}"),
                                            );
                                        }
                                        break;
                                    }
                                }
                            }
                        })
                        .ok()
                }
            }
        };

        {
            let mut threads = self
                .threads
                .lock()
                .map_err(|_| "engine state poisoned".to_string())?;
            threads.clear();
            threads.push(client_to_upstream);
            threads.push(upstream_to_client);
            if let Some(t) = lan_advertiser {
                threads.push(t);
            }
            if let Some(t) = nether_discovery {
                threads.push(t);
            }
        }

        {
            let mut guard = self
                .core
                .lock()
                .map_err(|_| "engine state poisoned".to_string())?;
            guard.state = EngineState::Running;
            guard.started_at = Some(Instant::now());
            guard.lan_port_bound = lan_port_bound;
            guard.lan_multicast_joined = lan_multicast_joined;
            guard.lan_self_test = None;
        }

        logs().push(
            "info",
            "relay",
            format!(
                "relay running: :{} -> {}:{} (Minecraft {} / protocol {})",
                local_port,
                host,
                port,
                mc_version,
                mc_protocol
            ),
        );
        logs().push(
            "info",
            "relay",
            format!(
                "JOIN: open Minecraft -> Servers -> Add Server -> 127.0.0.1 : {} (RakNet, custom IP path)",
                local_port
            ),
        );

        // LAN self-test: emulate Minecraft's own discovery query (multicast
        // AND broadcast to :19132) once the responders are up. The result
        // splits "packets never arrive" from "reply is wrong" — the two
        // remaining causes of an empty Friends → LAN list.
        if !lan_suppressed && lan_port_bound {
            let stop_st = Arc::clone(&self.stop);
            let core_st = Arc::clone(&self.core);
            let _ = thread::Builder::new()
                .name("lan-selftest".into())
                .spawn(move || {
                    thread::sleep(Duration::from_millis(400));
                    if stop_st.load(Ordering::Relaxed) {
                        return;
                    }
                    let m = lan_self_probe(SocketAddr::from((
                        Ipv4Addr::new(224, 0, 2, 60),
                        protocol::DEFAULT_PORT,
                    )));
                    let b = lan_self_probe(SocketAddr::from((
                        Ipv4Addr::new(255, 255, 255, 255),
                        protocol::DEFAULT_PORT,
                    )));
                    if let Ok(mut g) = core_st.lock() {
                        g.lan_self_test = Some((m, b));
                    }
                    let word = |ok: bool| if ok { "ok" } else { "FAILED" };
                    logs().push(
                        "info",
                        "relay",
                        format!("LAN self-test: multicast {}, broadcast {}", word(m), word(b)),
                    );
                });
        }
        Ok(())
    }

    /// Stops the relay and joins worker threads (bounded wait).
    pub fn stop(&self) -> Result<(), String> {
        {
            let mut guard = self
                .core
                .lock()
                .map_err(|_| "engine state poisoned".to_string())?;
            if guard.state == EngineState::Idle {
                return Ok(());
            }
            guard.state = EngineState::Stopping;
        }

        self.stop.store(true, Ordering::SeqCst);

        let threads = std::mem::take(
            &mut *self
                .threads
                .lock()
                .map_err(|_| "engine state poisoned".to_string())?,
        );
        for handle in threads {
            // Workers wake at most every READ_TIMEOUT, so this returns quickly.
            let _ = handle.join();
        }

        let mut guard = self
            .core
            .lock()
            .map_err(|_| "engine state poisoned".to_string())?;
        guard.state = EngineState::Idle;
        guard.started_at = None;
        guard.clients.clear();
        self.counters.last_v4.store(0, Ordering::Relaxed);
        logs().push("info", "relay", "relay stopped");
        Ok(())
    }
}

/// Result of a real RakNet unconnected ping.
pub struct PingOutcome {
    pub rtt_ms: u64,
    pub motd: String,
    pub server_version: String,
}

/// Sends a RakNet unconnected ping and waits (up to `timeout`) for a pong.
pub fn ping(host: &str, port: u16, timeout: Duration) -> Result<PingOutcome, String> {
    let target = format!("{}:{}", host, port);
    let addr = target
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve {}: {}", host, e))?
        .next()
        .ok_or_else(|| format!("no addresses found for {}", host))?;

    let socket = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| format!("socket error: {}", e))?;
    socket
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("socket config failed: {}", e))?;

    let sent_at = now_ms();
    let mut packet = Vec::with_capacity(33);
    packet.push(protocol::RAKNET_UNCONNECTED_PING);
    packet.extend_from_slice(&(sent_at as i64).to_be_bytes());
    packet.extend_from_slice(&protocol::RAKNET_MAGIC);
    packet.extend_from_slice(&(0x2F12A47B9E5D3C10u64 as i64).to_be_bytes());

    socket
        .send_to(&packet, addr)
        .map_err(|e| format!("send failed: {}", e))?;

    let mut buf = vec![0u8; 4_096];
    loop {
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => {
                let payload = &buf[..n];
                if payload.first().copied() != Some(protocol::RAKNET_UNCONNECTED_PONG) {
                    continue;
                }
                let (motd, version) = protocol::parse_pong_status(payload)
                    .unwrap_or_else(|| (String::new(), String::new()));
                let rtt = now_ms().saturating_sub(sent_at);
                return Ok(PingOutcome {
                    rtt_ms: rtt,
                    motd,
                    server_version: version,
                });
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                return Err(format!(
                    "no reply from {} within {}ms",
                    target,
                    timeout.as_millis()
                ));
            }
            Err(e) => return Err(format!("receive failed: {}", e)),
        }
    }
}
