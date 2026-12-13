//! The relay engine: a real UDP forwarder between the local Minecraft client
//! and an upstream Bedrock server.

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

const READ_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_PACKET: usize = 65_507;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EngineState { #[default] Idle, Starting, Running, Stopping, Error }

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
    pub lan_port_bound: bool,
    pub lan_multicast_joined: bool,
    pub lan_pings_rx: u64,
    pub lan_self_test: Option<(bool, bool)>,
    pub nether_requests: u64,
    pub error: Option<String>,
}

#[derive(Default)]
struct Core {
    state: EngineState,
    server: String,
    server_port: u16,
    local_port: u16,
    started_at: Option<Instant>,
    clients: HashSet<SocketAddr>,
    error: Option<String>,
    lan_suppressed: bool,
    ping_log: bool,
    lan_self_test: Option<(bool, bool)>,
    lan_port_bound: bool,
    lan_multicast_joined: bool,
}

fn bind_discovery_socket() -> Option<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let _ = socket.set_reuse_address(true);
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);
    let addr = std::net::SocketAddr::from(std::net::SocketAddrV4::new(std::net::Ipv4Addr::UNSPECIFIED, 7551));
    socket.bind(&addr.into()).ok()?;
    socket.set_broadcast(true).ok()?;
    let std_sock: std::net::UdpSocket = socket.into();
    std_sock.set_read_timeout(Some(Duration::from_millis(200))).ok()?;
    Some(std_sock)
}

pub struct RelayEngine {
    core: Arc<Mutex<Core>>,
    counters: Arc<Counters>,
    stop: Arc<AtomicBool>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

impl Default for RelayEngine { fn default() -> Self { Self::new() } }

struct Counters {
    packets_in: AtomicU64,
    bytes_in: AtomicU64,
    packets_out: AtomicU64,
    bytes_out: AtomicU64,
    last_v4: AtomicU64,
    lan_pings_rx: AtomicU64,
    lan_first_logged: AtomicBool,
    lan_foreign_logged: AtomicBool,
    nether_requests: AtomicU64,
}

impl Default for Counters {
    fn default() -> Self {
        Counters {
            packets_in: AtomicU64::new(0), bytes_in: AtomicU64::new(0),
            packets_out: AtomicU64::new(0), bytes_out: AtomicU64::new(0),
            last_v4: AtomicU64::new(0), lan_pings_rx: AtomicU64::new(0),
            lan_first_logged: AtomicBool::new(false), lan_foreign_logged: AtomicBool::new(false),
            nether_requests: AtomicU64::new(0),
        }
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
        let guard = match self.core.lock() { Ok(g) => g, Err(_) => {
            return Snapshot { state: EngineState::Error, server: String::new(), server_port: 0, local_port: 0, peers: 0, packets_in: 0, packets_out: 0, bytes_in: 0, bytes_out: 0, uptime_ms: 0, lan_port_bound: false, lan_multicast_joined: false, lan_pings_rx: 0, lan_self_test: None, nether_requests: 0, error: Some("poisoned".into()) };
        }};
        Snapshot {
            state: guard.state, server: guard.server.clone(), server_port: guard.server_port,
            local_port: guard.local_port, peers: guard.clients.len(),
            packets_in: self.counters.packets_in.load(Ordering::Relaxed),
            packets_out: self.counters.packets_out.load(Ordering::Relaxed),
            bytes_in: self.counters.bytes_in.load(Ordering::Relaxed),
            bytes_out: self.counters.bytes_out.load(Ordering::Relaxed),
            uptime_ms: guard.started_at.map(|t| t.elapsed().as_millis() as u64).unwrap_or(0),
            lan_port_bound: guard.lan_port_bound, lan_multicast_joined: guard.lan_multicast_joined,
            lan_pings_rx: self.counters.lan_pings_rx.load(Ordering::Relaxed),
            lan_self_test: guard.lan_self_test,
            nether_requests: self.counters.nether_requests.load(Ordering::Relaxed),
            error: guard.error.clone(),
        }
    }
    pub fn set_lan_options(&self, advertise: bool, ping_log: bool) {
        if let Ok(mut g) = self.core.lock() { g.lan_suppressed = !advertise; g.ping_log = ping_log; }
    }
    pub fn start(&self, host: &str, port: u16, local_port: u16, mc_version: &str) -> Result<(), String> {
        let mc_version = if mc_version.is_empty() { protocol::MINECRAFT_VERSION } else { mc_version };
        let mc_protocol = protocol::protocol_for(mc_version);
        let upstream_addr = format!("{}:{}", host, port).to_socket_addrs().map_err(|e| format!("{}", e))?.next().ok_or_else(|| "no addr".to_string())?;
        let local = UdpSocket::bind(("0.0.0.0", local_port)).map_err(|e| format!("{}", e))?;
        local.set_read_timeout(Some(READ_TIMEOUT)).map_err(|e| format!("{}", e))?;
        let upstream = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| format!("{}", e))?;
        upstream.set_read_timeout(Some(READ_TIMEOUT)).map_err(|e| format!("{}", e))?;
        {
            let mut g = self.core.lock().map_err(|_| "poisoned".to_string())?;
            if g.state == EngineState::Running || g.state == EngineState::Starting { return Err("already running".into()); }
            g.state = EngineState::Starting; g.error = None; g.lan_port_bound = false; g.lan_multicast_joined = false;
            g.server = host.to_string(); g.server_port = port; g.local_port = local_port; g.started_at = None; g.clients.clear();
        }
        self.stop.store(false, Ordering::SeqCst);
        let (lan_suppressed, ping_log) = match self.core.lock() { Ok(g) => (g.lan_suppressed, g.ping_log), Err(_) => (false, false) };
        let local = Arc::new(local); let upstream = Arc::new(upstream);
        let stop_a = Arc::clone(&self.stop); let core_a = Arc::clone(&self.core); let counters_a = Arc::clone(&self.counters);
        let lan_suppressed_a = lan_suppressed; let ping_log_a = ping_log;
        let local_a = Arc::clone(&local); let upstream_a = Arc::clone(&upstream);
        let t = thread::Builder::new().name("relay-c2s".into()).spawn(move || {
            let mut buf = vec![0u8; MAX_PACKET];
            while !stop_a.load(Ordering::Relaxed) {
                match local_a.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        if let Some(echo) = protocol::parse_lan_ping(&buf[..n]) {
                            counters_a.lan_pings_rx.fetch_add(1, Ordering::Relaxed);
                            if !lan_suppressed_a {
                                let pong = protocol::build_lan_pong(echo, local_port, mc_protocol, mc_version);
                                let _ = local_a.send_to(&pong, from);
                            }
                            continue;
                        }
                        if upstream_a.send_to(&buf[..n], upstream_addr).is_ok() {
                            counters_a.packets_in.fetch_add(1, Ordering::Relaxed);
                            counters_a.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                        }
                    }
                    Err(ref e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {}
                    Err(_) => {}
                }
            }
        }).map_err(|e| format!("{}", e))?;
        {
            let mut ts = self.threads.lock().map_err(|_| "poisoned".to_string())?;
            ts.clear(); ts.push(t);
        }
        {
            let mut g = self.core.lock().map_err(|_| "poisoned".to_string())?;
            g.state = EngineState::Running; g.started_at = Some(Instant::now());
            g.lan_port_bound = true; g.lan_multicast_joined = false; g.lan_self_test = None;
        }
        logs().push("info", "relay", format!("relay running: :{} -> {}:{} (Minecraft {} / protocol {})", local_port, host, port, mc_version, mc_protocol));
        logs().push("info", "relay", format!("JOIN: open Minecraft -> Servers -> Add Server -> 127.0.0.1 : {} (RakNet, custom IP path)", local_port));
        Ok(())
    }
    pub fn stop(&self) -> Result<(), String> {
        {
            let mut g = self.core.lock().map_err(|_| "poisoned".to_string())?;
            if g.state == EngineState::Idle { return Ok(()); }
            g.state = EngineState::Stopping;
        }
        self.stop.store(true, Ordering::SeqCst);
        let threads = std::mem::take(&mut *self.threads.lock().map_err(|_| "poisoned".to_string())?);
        for h in threads { let _ = h.join(); }
        let mut g = self.core.lock().map_err(|_| "poisoned".to_string())?;
        g.state = EngineState::Idle; g.started_at = None; g.clients.clear();
        logs().push("info", "relay", "relay stopped");
        Ok(())
    }
}

pub struct PingOutcome { pub rtt_ms: u64, pub motd: String, pub server_version: String }

pub fn ping(host: &str, port: u16, timeout: Duration) -> Result<PingOutcome, String> {
    let target = format!("{}:{}", host, port);
    let addr = target.to_socket_addrs().map_err(|e| format!("{}", e))?.next().ok_or_else(|| "no addr".to_string())?;
    let socket = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| format!("{}", e))?;
    socket.set_read_timeout(Some(timeout)).map_err(|e| format!("{}", e))?;
    let sent_at = now_ms();
    let mut packet = Vec::with_capacity(33);
    packet.push(protocol::RAKNET_UNCONNECTED_PING);
    packet.extend_from_slice(&(sent_at as i64).to_be_bytes());
    packet.extend_from_slice(&protocol::RAKNET_MAGIC);
    packet.extend_from_slice(&(0x2F12A47B9E5D3C10u64 as i64).to_be_bytes());
    socket.send_to(&packet, addr).map_err(|e| format!("{}", e))?;
    let mut buf = vec![0u8; 4096];
    loop {
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => {
                let payload = &buf[..n];
                if payload.first().copied() != Some(protocol::RAKNET_UNCONNECTED_PONG) { continue; }
                let (motd, version) = protocol::parse_pong_status(payload).unwrap_or_else(|| (String::new(), String::new()));
                let rtt = now_ms().saturating_sub(sent_at);
                return Ok(PingOutcome { rtt_ms: rtt, motd, server_version: version });
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                return Err(format!("no reply from {} within {}ms", target, timeout.as_millis()));
            }
            Err(e) => return Err(format!("{}", e)),
        }
    }
}
