//! Module registry for the ProtoHax-style Modules menu.
//!
//! Every entry maps to a real, persisted behavior in [`crate::state::Settings`]
//! and is honored by the engine/launch code paths — there are no
//! decorative toggles.

use crate::state::Settings;

pub struct ModuleDef {
    /// Stable id, also the Settings field name.
    pub id: &'static str,
    /// Menu category (rail tab), e.g. "Relay".
    pub category: &'static str,
    /// Display name in the menu row.
    pub name: &'static str,
}

/// Order matters: it defines the rail tabs and the row order inside them.
pub const MODULES: &[ModuleDef] = &[
    ModuleDef {
        id: "lan_advertise",
        category: "Relay",
        name: "LAN advertisement",
    },
    ModuleDef {
        id: "multicast_lock",
        category: "Relay",
        name: "Wi-Fi multicast lock",
    },
    ModuleDef {
        id: "wake_lock",
        category: "Relay",
        name: "Keep screen awake",
    },
    ModuleDef {
        id: "ping_log",
        category: "Relay",
        name: "Log LAN pings",
    },
    ModuleDef {
        id: "auto_launch",
        category: "Minecraft",
        name: "Auto-launch Minecraft",
    },
    ModuleDef {
        id: "chat_log",
        category: "Chat",
        name: "Log chat messages",
    },
];

/// Unique categories in registry order (the rail tabs).
pub fn categories() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for m in MODULES {
        if !out.contains(&m.category) {
            out.push(m.category);
        }
    }
    out
}

/// Current value of a module toggle.
pub fn get(settings: &Settings, id: &str) -> bool {
    match id {
        "lan_advertise" => settings.lan_advertise,
        "multicast_lock" => settings.multicast_lock,
        "wake_lock" => settings.wake_lock,
        "ping_log" => settings.ping_log,
        "auto_launch" => settings.auto_launch,
        "chat_log" => settings.chat_log,
        _ => false,
    }
}

/// Flip a module toggle (caller persists with `store.save_settings()`).
pub fn set(settings: &mut Settings, id: &str, value: bool) {
    match id {
        "lan_advertise" => settings.lan_advertise = value,
        "multicast_lock" => settings.multicast_lock = value,
        "wake_lock" => settings.wake_lock = value,
        "ping_log" => settings.ping_log = value,
        "auto_launch" => settings.auto_launch = value,
        "chat_log" => settings.chat_log = value,
        _ => {}
    }
}
