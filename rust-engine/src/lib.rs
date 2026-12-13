//! Bedrock Relay engine: JNI surface (legacy bridge) plus the core relay
//! implementation that the Rust GUI links in-process.
//!
//! Every exported JNI function returns a JSON envelope — no status value
//! is ever synthesized on this side of the bridge.

pub mod engine;
pub mod logging;
pub mod nethernet;
pub mod protocol;

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::{json, Value};

use engine::{ping, RelayEngine};

fn shared_engine() -> &'static Mutex<RelayEngine> {
    static ENGINE: OnceLock<Mutex<RelayEngine>> = OnceLock::new();
    ENGINE.get_or_init(|| Mutex::new(RelayEngine::new()))
}

fn reply(env: &mut JNIEnv, value: Value) -> jstring {
    match env.new_string(value.to_string()) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

fn error_reply(env: &mut JNIEnv, message: impl AsRef<str>) -> jstring {
    reply(env, json!({ "ok": false, "error": message.as_ref() }))
}

fn read_string(env: &mut JNIEnv, value: &JString) -> String {
    // jni0.21: get_string returns JavaStr, which converts via From<JavaStr> for String.
    env.get_string(value)
        .map(String::from)
        .unwrap_or_default()
}

/// Initializes the engine and reports build/target metadata.
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativeInit(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    logging::logs().push(
        "info",
        "engine",
        format!(
            "native engine ready (Minecraft {} / protocol {})",
            protocol::MINECRAFT_VERSION,
            protocol::PROTOCOL_VERSION
        ),
    );
    reply(
        &mut env,
        json!({
            "ok": true,
            "engine_version": env!("CARGO_PKG_VERSION"),
            "mc_version": protocol::MINECRAFT_VERSION,
            "protocol": protocol::PROTOCOL_VERSION,
        }),
    )
}

/// Starts the relay. `host`/`port` are the upstream server, `local_port` is
/// where Minecraft should connect (0.0.0.0:local_port — reached via the
/// device's LAN address from the game).
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativeStart(
    mut env: JNIEnv,
    _cls: JClass,
    host: JString,
    port: i32,
    local_port: i32,
) -> jstring {
    let host = read_string(&mut env, &host);
    if host.trim().is_empty() {
        return error_reply(&mut env, "server address is empty");
    }
    if !(1..=65535).contains(&port) || !(1..=65535).contains(&local_port) {
        return error_reply(&mut env, "port out of range (1-65535)");
    }

    let engine = match shared_engine().lock() {
        Ok(g) => g,
        Err(_) => return error_reply(&mut env, "engine state poisoned"),
    };
    match engine.start(&host, port as u16, local_port as u16, protocol::MINECRAFT_VERSION) {
        Ok(()) => reply(&mut env, json!({ "ok": true })),
        Err(message) => {
            logging::logs().push("error", "engine", format!("start failed: {}", message));
            error_reply(&mut env, message)
        }
    }
}

/// Requests a graceful stop; joins the worker threads before replying.
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativeStop(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let engine = match shared_engine().lock() {
        Ok(g) => g,
        Err(_) => return error_reply(&mut env, "engine state poisoned"),
    };
    match engine.stop() {
        Ok(()) => reply(&mut env, json!({ "ok": true })),
        Err(message) => error_reply(&mut env, message),
    }
}

/// Returns the live engine snapshot (state, counters, error).
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativeStatus(
    mut env: JNIEnv,
    _cls: JClass,
) -> jstring {
    let snapshot = match shared_engine().lock() {
        Ok(g) => g.status(),
        Err(_) => {
            return reply(
                &mut env,
                json!({
                    "state": "error",
                    "server": "", "server_port": 0, "local_port": 0,
                    "peers": 0,
                    "packets_in": 0, "packets_out": 0,
                    "bytes_in": 0, "bytes_out": 0,
                    "uptime_ms": 0,
                    "error": "engine state poisoned",
                }),
            )
        }
    };
    match serde_json::to_value(&snapshot) {
        Ok(value) => reply(&mut env, value),
        Err(e) => error_reply(&mut env, format!("status serialization failed: {}", e)),
    }
}

/// Returns log records with `id > since_id`.
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativePollLogs(
    mut env: JNIEnv,
    _cls: JClass,
    since_id: i64,
) -> jstring {
    let since = since_id.max(0) as u64;
    let records = logging::logs().since(since);
    let last = logging::logs().last_id();
    reply(
        &mut env,
        json!({
            "ok": true,
            "last_id": last,
            "logs": records,
        }),
    )
}

/// Real RakNet unconnected ping used by the dashboard "Ping" action.
#[no_mangle]
pub extern "system" fn Java_com_bedrockrelay_client_engine_NativeEngineBridge_nativePing(
    mut env: JNIEnv,
    _cls: JClass,
    host: JString,
    port: i32,
) -> jstring {
    let host = read_string(&mut env, &host);
    if host.trim().is_empty() || !(1..=65535).contains(&port) {
        return reply(
            &mut env,
            json!({ "ok": false, "error": "invalid target" }),
        );
    }
    match ping(&host, port as u16, Duration::from_millis(1_500)) {
        Ok(outcome) => reply(
            &mut env,
            json!({
                "ok": true,
                "rtt_ms": outcome.rtt_ms,
                "motd": outcome.motd,
                "server_version": outcome.server_version,
            }),
        ),
        Err(message) => reply(&mut env, json!({ "ok": false, "error": message })),
    }
}
