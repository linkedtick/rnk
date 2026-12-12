//! Tokio-backed networking state for the UI: LAN discovery scans and
//! per-server ping checks, delivered to the render thread over channels.

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use mc_net::LanServer;

#[derive(Clone)]
pub struct PingResult {
    pub ok: bool,
    pub text: String,
}

pub struct NetUi {
    rt: tokio::runtime::Runtime,
    pub lan: Vec<LanServer>,
    pub scanning: bool,
    scan_rx: Option<Receiver<Vec<LanServer>>>,
    pub last_scan_ms: u64,
    /// `host:port` → latest ping result (saved/manual servers).
    pub pings: HashMap<String, PingResult>,
    ping_rx: Option<Receiver<(String, PingResult)>>,
}

impl NetUi {
    pub fn new() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        NetUi {
            rt,
            lan: Vec::new(),
            scanning: false,
            scan_rx: None,
            last_scan_ms: 0,
            pings: HashMap::new(),
            ping_rx: None,
        }
    }

    /// Kicks off a real LAN scan (multicast + broadcast RakNet pings).
    pub fn start_scan(&mut self) {
        if self.scanning {
            return;
        }
        self.scanning = true;
        let (tx, rx) = mpsc::channel();
        self.scan_rx = Some(rx);
        self.rt.spawn(async move {
            let started = std::time::Instant::now();
            let mut found = mc_net::scan_lan(Duration::from_millis(2500)).await;
            // Never list our own relay advertisement — joining it would
            // point the relay at itself.
            found.retain(|s| s.info.name != relay_engine::protocol::RELAY_MOTD_NAME);
            relay_engine::log_info!(
                "net",
                "LAN scan done in {} ms: {} server(s) replied",
                started.elapsed().as_millis(),
                found.len()
            );
            let _ = tx.send(found);
        });
    }

    /// Async single-server ping (host resolved inside the runtime) with
    /// measured RTT; the latest ping wins.
    pub fn start_ping(&mut self, key: String, host: String, port: u16) {
        let (tx, rx) = mpsc::channel();
        self.ping_rx = Some(rx);
        self.rt.spawn(async move {
            let addr = tokio::net::lookup_host((host.as_str(), port))
                .await
                .ok()
                .and_then(|mut it| it.next());
            let Some(addr) = addr else {
                relay_engine::log_warn!("net", "ping: cannot resolve {host}:{port}");
                let _ = tx.send((
                    key,
                    PingResult {
                        ok: false,
                        text: format!("cannot resolve {host}:{port}"),
                    },
                ));
                return;
            };
            relay_engine::log_info!("net", "ping → {addr} (RakNet unconnected ping)");
            let result = match mc_net::ping_server(addr, Duration::from_millis(2500)).await {
                Ok(ping) => {
                    let text = match &ping.info {
                        Some(i) if !i.name.is_empty() => format!(
                            "{} ms — {} ({}/{})",
                            ping.rtt_ms, i.name, i.players, i.max_players
                        ),
                        Some(i) => format!("{} ms — {} players online", ping.rtt_ms, i.players),
                        None => format!("{} ms — pong", ping.rtt_ms),
                    };
                    relay_engine::log_info!("net", "ping {addr} ok: {text}");
                    PingResult { ok: true, text }
                }
                Err(e) => {
                    relay_engine::log_warn!("net", "ping {addr} failed: {e}");
                    PingResult { ok: false, text: e }
                }
            };
            let _ = tx.send((key, result));
        });
    }

    /// Drains finished scans/pings into the visible state.
    pub fn poll(&mut self) {
        if let Some(rx) = &self.scan_rx {
            match rx.try_recv() {
                Ok(found) => {
                    self.lan = found;
                    self.scanning = false;
                    self.scan_rx = None;
                    self.last_scan_ms = crate::state::now_ms();
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.scanning = false;
                    self.scan_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let mut pending = Vec::new();
        let mut dead = false;
        if let Some(rx) = &self.ping_rx {
            loop {
                match rx.try_recv() {
                    Ok(v) => pending.push(v),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        dead = true;
                        break;
                    }
                }
            }
        }
        if dead {
            self.ping_rx = None;
        }
        for (key, result) in pending {
            self.pings.insert(key, result);
        }
    }
}
