//! In-memory, bounded log buffer shared with the Kotlin layer.
//!
//! The engine never writes credentials or tokens to the log; messages are
//! plain ASCII status/error text produced by this crate.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

const MAX_ENTRIES: usize = 2_000;

#[derive(Clone, Serialize)]
pub struct LogRecord {
    pub id: u64,
    /// Epoch milliseconds.
    pub ts: u64,
    /// One of: debug | info | warn | error.
    pub level: String,
    pub tag: String,
    pub msg: String,
}

struct Inner {
    entries: VecDeque<LogRecord>,
    next_id: u64,
}

pub struct LogStore {
    inner: Mutex<Inner>,
}

impl LogStore {
    fn new() -> Self {
        LogStore {
            inner: Mutex::new(Inner {
                entries: VecDeque::new(),
                next_id: 1,
            }),
        }
    }

    pub fn push(&self, level: &str, tag: &str, msg: impl Into<String>) {
        let mut guard = match self.inner.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let id = guard.next_id;
        guard.next_id += 1;
        guard.entries.push_back(LogRecord {
            id,
            ts: now_ms(),
            level: level.to_string(),
            tag: tag.to_string(),
            msg: msg.into(),
        });
        while guard.entries.len() > MAX_ENTRIES {
            guard.entries.pop_front();
        }
    }

    /// Returns every record with `id > since`, preserving order.
    pub fn since(&self, since: u64) -> Vec<LogRecord> {
        match self.inner.lock() {
            Ok(guard) => guard
                .entries
                .iter()
                .filter(|record| record.id > since)
                .cloned()
                .collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn last_id(&self) -> u64 {
        match self.inner.lock() {
            Ok(guard) => guard.entries.back().map(|r| r.id).unwrap_or(0),
            Err(_) => 0,
        }
    }
}

pub fn logs() -> &'static LogStore {
    static STORE: OnceLock<LogStore> = OnceLock::new();
    STORE.get_or_init(LogStore::new)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[macro_export]
macro_rules! log_info {
    ($tag:expr, $($arg:tt)*) => {
        $crate::logging::logs().push("info", $tag, format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($tag:expr, $($arg:tt)*) => {
        $crate::logging::logs().push("warn", $tag, format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($tag:expr, $($arg:tt)*) => {
        $crate::logging::logs().push("error", $tag, format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_debug {
    ($tag:expr, $($arg:tt)*) => {
        $crate::logging::logs().push("debug", $tag, format!($($arg)*))
    };
}
