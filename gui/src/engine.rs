//! In-process binding to the relay engine.
//!
//! The GUI links `relay_engine` as an ordinary Rust dependency, so status
//! reads and log tailing are direct memory reads — no JNI, no JSON
//! serialization round-trips. Blocking operations (start/stop/ping) run on
//! a single worker thread and report back through a channel.

use relay_engine::engine::{PingOutcome, RelayEngine, Snapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

static ENGINE: OnceLock<RelayEngine> = OnceLock::new();

/// Process-wide engine instance (shared by the JNI bridge and this GUI).
pub fn engine() -> &'static RelayEngine {
    ENGINE.get_or_init(RelayEngine::new)
}

pub enum Op {
    Start {
        host: String,
        port: u16,
        local_port: u16,
        /// Modules: hold the Wi-Fi multicast lock for the session.
        multicast_lock: bool,
        /// Modules: hold a partial wake lock for the session.
        wake_lock: bool,
        /// Modules: answer LAN discovery pings (Friends → LAN Games).
        lan_advertise: bool,
        /// Modules: log every answered LAN ping.
        ping_log: bool,
        /// Target Minecraft version string (1.21.111.1 or 1.26.66.1).
        mc_version: String,
    },
    Stop,
    Ping { host: String, port: u16 },
}

pub enum OpDone {
    Start(Result<(), String>),
    Stop(Result<(), String>),
    Ping(Result<PingOutcome, String>),
}

pub struct EngineHandle {
    ops_tx: Sender<Op>,
    done_rx: Mutex<Receiver<OpDone>>,
    busy: AtomicBool,
}

impl EngineHandle {
    pub fn start_worker() -> Self {
        let (ops_tx, ops_rx) = mpsc::channel::<Op>();
        let (done_tx, done_rx) = mpsc::channel::<OpDone>();
        thread::Builder::new()
            .name("gui-engine-op".into())
            .spawn(move || {
                while let Ok(op) = ops_rx.recv() {
                    let done = match op {
                        Op::Start {
                            host,
                            port,
                            local_port,
                            multicast_lock,
                            wake_lock,
                            lan_advertise,
                            ping_log,
                            mc_version,
                        } => {
                            // Android drops multicast traffic without the
                            // Wi-Fi multicast lock — hold it for the LAN
                            // advertisement (non-fatal if unavailable).
                            if multicast_lock {
                                if let Err(e) = crate::mc_detect::acquire_multicast_lock() {
                                    relay_engine::log_warn!("gui", "multicast lock: {e}");
                                }
                            }
                            // Keep the CPU awake: the relay answers LAN
                            // pings while Minecraft is foregrounded and
                            // this app is backgrounded.
                            if wake_lock {
                                if let Err(e) = crate::mc_detect::acquire_wake_lock() {
                                    relay_engine::log_warn!("gui", "wake lock: {e}");
                                }
                            }
                            engine().set_lan_options(lan_advertise, ping_log);
                            let result = engine().start(&host, port, local_port, &mc_version);
                            if result.is_err() {
                                crate::mc_detect::release_multicast_lock();
                                crate::mc_detect::release_wake_lock();
                            }
                            OpDone::Start(result)
                        }
                        Op::Stop => {
                            let result = engine().stop();
                            crate::mc_detect::release_multicast_lock();
                            crate::mc_detect::release_wake_lock();
                            OpDone::Stop(result)
                        }
                        Op::Ping { host, port } => OpDone::Ping(relay_engine::engine::ping(
                            &host,
                            port,
                            Duration::from_millis(1500),
                        )),
                    };
                    if done_tx.send(done).is_err() {
                        break;
                    }
                }
            })
            .expect("failed to start engine-op worker");
        EngineHandle {
            ops_tx,
            done_rx: Mutex::new(done_rx),
            busy: AtomicBool::new(false),
        }
    }

    /// Queues an operation. Returns false when one is already in flight.
    pub fn submit(&self, op: Op) -> bool {
        if self.busy.swap(true, Ordering::SeqCst) {
            return false;
        }
        if self.ops_tx.send(op).is_err() {
            self.busy.store(false, Ordering::SeqCst);
            return false;
        }
        true
    }

    /// Drains one completed operation, if any.
    pub fn poll(&self) -> Option<OpDone> {
        let rx = self.done_rx.lock().ok()?;
        match rx.try_recv() {
            Ok(done) => {
                self.busy.store(false, Ordering::SeqCst);
                Some(done)
            }
            Err(_) => None,
        }
    }

    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Cheap status snapshot straight from the engine's shared state.
    pub fn status(&self) -> Snapshot {
        engine().status()
    }
}
