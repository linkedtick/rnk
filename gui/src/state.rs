//! Persistent app state: relay configurations, settings, and the UI-side
//! log feed. Plain JSON in the app's internal data directory. Microsoft
//! accounts live in `mc_auth`'s encrypted store, not here.

use relay_engine::logging::{self, LogRecord};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static SEQ: AtomicU64 = AtomicU64::new(1);

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn new_id(prefix: &str) -> String {
    format!("{}-{}-{}", prefix, now_ms(), SEQ.fetch_add(1, Ordering::Relaxed))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RelayConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub local_port: u16,
    pub created_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub dark_theme: bool,
    pub poll_interval_ms: u32,
    pub low_power: bool,
    /// Minimum level shown in the Logs screen: debug | info | warn | error.
    pub log_level: String,
    pub auto_scroll: bool,
    /// Last Connect target (so the button keeps working across restarts).
    #[serde(default)]
    pub last_host: String,
    #[serde(default)]
    pub last_port: u16,
    #[serde(default)]
    pub last_local: u16,
    /// Modules (ProtoHax-style menu) — each one drives a real code path.
    /// Auto-open Minecraft when the relay starts.
    #[serde(default = "default_true")]
    pub auto_launch: bool,
    /// Hold a partial wake lock while the relay runs.
    #[serde(default = "default_true")]
    pub wake_lock: bool,
    /// Hold the Wi-Fi multicast lock (Android drops multicast without it).
    #[serde(default = "default_true")]
    pub multicast_lock: bool,
    /// Answer LAN discovery pings on :19132 (Friends → LAN Games).
    #[serde(default = "default_true")]
    pub lan_advertise: bool,
    /// Log every answered LAN ping with its source address.
    #[serde(default)]
    pub ping_log: bool,
    /// Target Minecraft version the relay advertises for (1.21.111.1 or 1.26.66.1).
    #[serde(default = "default_version")]
    pub target_version: String,
    /// Log chat messages seen on the relayed connection.
    #[serde(default)]
    pub chat_log: bool,
}

fn default_true() -> bool {
    true
}

fn default_version() -> String {
    "1.26.66.1".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            dark_theme: true,
            poll_interval_ms: 1000,
            low_power: false,
            log_level: "debug".to_string(),
            auto_scroll: true,
            last_host: String::new(),
            last_port: 0,
            last_local: 0,
            auto_launch: true,
            wake_lock: true,
            multicast_lock: true,
            lan_advertise: true,
            ping_log: false,
            target_version: "1.26.66.1".to_string(),
            chat_log: false,
        }
    }
}

pub struct Store {
    dir: PathBuf,
    pub configs: Vec<RelayConfig>,
    pub settings: Settings,
}

impl Store {
    pub fn load(dir: &Path) -> Self {
        let mut store = Store {
            dir: dir.to_path_buf(),
            configs: read_json(&dir.join("configs.json")).unwrap_or_default(),
            settings: read_json(&dir.join("settings.json")).unwrap_or_default(),
        };
        // First run: seed nothing — empty lists are shown honestly.
        std::fs::create_dir_all(&store.dir).ok();
        store
    }

    pub fn save_configs(&self) {
        write_json(&self.dir.join("configs.json"), &self.configs);
    }

    pub fn save_settings(&self) {
        write_json(&self.dir.join("settings.json"), &self.settings);
    }

    pub fn add_config(&mut self, name: &str, host: &str, port: u16, local_port: u16) {
        self.configs.push(RelayConfig {
            id: new_id("cfg"),
            name: name.to_string(),
            host: host.to_string(),
            port,
            local_port,
            created_at: now_ms(),
        });
        self.save_configs();
    }

    pub fn remove_config(&mut self, id: &str) {
        self.configs.retain(|c| c.id != id);
        self.save_configs();
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) {
    if let Ok(raw) = serde_json::to_string_pretty(value) {
        let _ = fs::write(path, raw);
    }
}

/// UI-side tail of the shared engine log store.
pub struct LogFeed {
    cursor: u64,
    pub entries: Vec<LogRecord>,
}

impl LogFeed {
    pub fn new() -> Self {
        LogFeed {
            cursor: 0,
            entries: Vec::new(),
        }
    }

    /// Pulls any new records from the engine's log store.
    pub fn poll(&mut self) {
        let fresh = logging::logs().since(self.cursor);
        for record in fresh {
            self.cursor = record.id;
            self.entries.push(record);
        }
        const UI_CAP: usize = 2_000;
        if self.entries.len() > UI_CAP {
            let excess = self.entries.len() - UI_CAP;
            self.entries.drain(0..excess);
        }
    }

    /// Clears the view only — the engine's bounded store is untouched.
    pub fn clear_view(&mut self) {
        self.entries.clear();
    }
}
