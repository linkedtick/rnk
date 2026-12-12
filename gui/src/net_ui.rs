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
    /// measured RTT; the latest ping wins. Tries every resolved address
    /// (IPv4 first) within a shared budget, then uses a full RakNet
    /// handshake as a second opinion so "no pong" never looks like a
    /// black box: if the handshake answers, the server is reachable.
    pub fn start_ping(&mut self, key: String, host: String, port: u16) {
        let (tx, rx) = mpsc::channel();
        self.ping_rx = Some(rx);
        self.rt.spawn(async move {
            let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
                .await
                .map(|it| it.collect())
                .unwrap_or_default();
            if resolved.is_empty() {
                relay_engine::log_warn!("net", "ping: cannot resolve {host}:{port}");
                let _ = tx.send((
                    key,
                    PingResult {
                        ok: false,
                        text: format!("cannot resolve {host}:{port}"),
                    },
                ));
                return;
            }
            // IPv4 first (Bedrock is v4-centric), dedup, cap the fan-out.
            let mut addrs = resolved;
            addrs.sort_by_key(|a| if a.is_ipv4() { 0u8 } else { 1 });
            addrs.dedup();
            addrs.truncate(4);

            // Shared budget so N addresses never multiply the wait.
            let per = Duration::from_millis(
                (5_000u128 / addrs.len() as u128).max(1_500) as u64,
            );
            let addr_list = addrs
                .iter()
                .map(|a| a.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            relay_engine::log_info!(
                "net",
                "ping -> {addr_list} (RakNet unconnected ping, {} address(es), {} ms each)",
                addrs.len(),
                per.as_millis()
            );

            let mut last_err = String::new();
            for addr in &addrs {
                match mc_net::ping_server(*addr, per).await {
                    Ok(ping) => {
                        let text = match &ping.info {
                            Some(i) if !i.name.is_empty() => format!(
                                "{} ms — {} ({}/{})",
                                ping.rtt_ms, i.name, i.players, i.max_players
                            ),
                            Some(i) => {
                                format!("{} ms — {} players online", ping.rtt_ms, i.players)
                            }
                            None => format!("{} ms — pong", ping.rtt_ms),
                        };
                        relay_engine::log_info!("net", "ping {addr} ok: {text}");
                        let _ = tx.send((key, PingResult { ok: true, text }));
                        return;
                    }
                    Err(e) => {
                        relay_engine::log_warn!("net", "ping {addr} failed: {e}");
                        last_err = format!("{addr}: {e}");
                    }
                }
            }

            // Second opinion: a full open-connection handshake. Many
            // firewalls/panels drop unconnected pings while still
            // forwarding real connection attempts — if the handshake is
            // answered the server IS reachable and joinable.
            let probe_addr = addrs[0];
            relay_engine::log_info!("net", "ping: no pong — trying RakNet handshake with {probe_addr}");
            let started = std::time::Instant::now();
            match mc_net::connect_probe(probe_addr, Duration::from_millis(2500)).await {
                Ok(_) => {
                    let text = format!(
                        "server reachable — RakNet handshake answered in {} ms (unconnected ping not answered)",
                        started.elapsed().as_millis()
                    );
                    relay_engine::log_info!("net", "ping probe: {text}");
                    let _ = tx.send((key, PingResult { ok: true, text }));
                }
                Err(pe) => {
                    let text = format!("{last_err}; handshake also got no reply ({pe})");
                    relay_engine::log_warn!("net", "ping probe: {text}");
                    let _ = tx.send((key, PingResult { ok: false, text }));
                }
            }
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
