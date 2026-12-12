pub mod accounts;
pub mod configs;
pub mod dashboard;
pub mod logs;
pub mod settings;

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Logs,
    Accounts,
    Settings,
    /// Not a bottom-navigation destination — reached from the overflow
    /// menu so the navigation bar stays exactly four items.
    Servers,
}

impl Tab {
    /// The four bottom-navigation destinations, in reference order.
    pub const ALL: [Tab; 4] = [
        Tab::Dashboard,
        Tab::Logs,
        Tab::Accounts,
        Tab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Dashboard => "Dashboard",
            Tab::Logs => "Logs",
            Tab::Accounts => "Accounts",
            Tab::Settings => "Settings",
            Tab::Servers => "Servers",
        }
    }
}

/// Formats an epoch-millis timestamp as UTC HH:MM:SS.
pub fn hhmmss(ts_ms: u64) -> String {
    let secs = ts_ms / 1000;
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}")
}

/// Formats a millisecond duration as a compact uptime string.
pub fn uptime(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

/// Formats a byte count as a compact human-readable string.
pub fn bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = n as f64;
    if f >= GB {
        format!("{:.1} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.1} KB", f / KB)
    } else {
        format!("{n} B")
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
