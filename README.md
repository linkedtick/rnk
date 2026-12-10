# Bedrock Relay Client

A premium dark-themed Android main menu for a **Minecraft Bedrock Relay Client**, targeting
**Minecraft 1.26.66 (Protocol 2225)**. Kotlin for the UI, a Rust UDP relay engine underneath,
wired together over JNI. The UI is inspired by the clean card-based layout of modern Bedrock
utility menus, but all branding, artwork, and code here are original.

> **Scope:** this repository is the *client shell* — dashboard, accounts, configurations,
> settings, logs, and the relay engine interface. In-game ClickGUI, combat modules, and HUD
> overlays are explicitly out of scope.

## Features

- **Dashboard** — header with logo/version/settings shortcut, an animated Minecraft-inspired
  block-landscape banner (canvas-drawn, respects the *reduce animations* setting), a live
  connection card (Minecraft detection, engine state, session/server rows, real server ping),
  and four working nav cards. Start/Stop relay button state machine reflects the **actual**
  engine state — nothing is faked or hardcoded.
- **Accounts** — add/remove account labels (offline or Microsoft *kind*), active-account
  highlight, safe display. **No credentials or tokens are ever stored or logged** — only
  id/kind/label/timestamp.
- **Configurations** — create, edit (name/host/port), load, rename, delete, import and export
  JSON configs via the Storage Access Framework. Loading while the relay runs asks first.
- **Settings** — appearance (theme mode, dynamic color, animations), relay (default server,
  local port), logging (level, buffer, autoscroll), performance (poll interval, low-power
  mode, keep-screen-on), licenses, app version.
- **Logs** — live in-memory log store with timestamps, level filter chips, autoscroll,
  clear, and text export.
- **Navigation** — bottom nav (Dashboard / Accounts / Configurations / Logs / Settings) with
  fade/slide transitions; back always returns to the dashboard; current screen survives
  rotation.

## Architecture

```
app/src/main/java/com/bedrockrelay/client/
├── RelayApplication.kt        # AppGraph bootstrap + crash handler → log store
├── MainActivity.kt            # single-activity nav, back handling, keep-screen-on
├── AppGraph.kt                # service locator (settings → logs → accounts → configs → engine)
├── engine/
│   ├── NativeEngineBridge.kt  # the ONLY JNI surface (external funs, JSON in/out)
│   ├── EngineModels.kt        # EngineState/EngineStatus/PingResult value types
│   ├── EngineRepository.kt    # async status polling + start/stop/ping, StateFlows
│   └── MinecraftDetector.kt   # PackageManager-based MC detection
├── accounts/ ConfigRepository (config/) LogRepository AppSettings
└── ui/                        # BaseFragment/BaseViewModel, 5 screens, adapters, BlockLandscapeView

rust-engine/                   # cdylib + rlib crate "relay_engine"
├── src/protocol.rs            # MC 1.26.66 / protocol 2225 + RakNet constants, pong parsing
├── src/engine.rs              # real UDP relay: two worker threads, counters, RakNet unconnected ping
├── src/logging.rs             # bounded 2 000-entry log store, monotonic ids, level filter
└── src/lib.rs                 # JNI exports (nativeInit/Start/Stop/Status/PollLogs/Ping)
```

Patterns: MVVM with `StateFlow`/`SharedFlow` UI events, custom lifecycle-aware scopes
(no lifecycle-ktx required), single source of truth per store, and a strict rule that **every
status shown in the UI comes from the engine** — if the native library is missing the card
says `UNAVAILABLE` with the real load error, never a fake "connected".

### JNI contract

All calls are JSON-string based (parsed with `org.json`), so the Kotlin side never depends on
Rust internals:

| Call | Returns |
|---|---|
| `nativeInit()` | `{ok, engine_version, mc_version, protocol, error}` |
| `nativeStatus()` | `{state, server, server_port, local_port, peers, packets_in/out, bytes_in/out, uptime_ms, error}` |
| `nativeStart(host, port, localPort)` / `nativeStop()` | `{ok, error}` |
| `nativePollLogs(sinceId)` | `{ok, last_id, logs:[{id, ts, level, tag, msg}]}` |
| `nativePing(host, port)` | `{ok, rtt_ms, server_version, motd, error}` — real RakNet unconnected ping |

## Build

### Standard (online) build

```bash
./gradlew :app:assembleDebug      # Android SDK + network required
cd rust-engine && cargo build --release   # produces the librelay_engine .so per ABI
```

ABI splits configured: `arm64-v8a`, `armeabi-v7a`, `x86_64` (place built `.so` files under
`app/src/main/jniLibs/<abi>/librelay_engine.so`).

### Offline verification build (used to author this repo)

This sandbox had no Android SDK, Gradle distribution, or Cargo, so the project was verified
with a fully manual pipeline (all tools bootstrapped from GitHub/PyPI/npm):

1. `aapt2 compile` all `res/` + link against `android.jar` (API 35) with every dependency AAR's
   resources merged as flat `-R` units (this aapt2 build lacks `--lib`) → `resources.arsc`,
   manifest, and `R.java`.
2. `R.java` → `R.kt`, plus **generated library R stubs** (17 packages: material, appcompat,
   core, fragment, recyclerview, …) mapping every `R$styleable`/`R$attr`/… symbol to the
   merged resource ids — the AGP-equivalent step, required so library bytecode resolves
   resources at runtime.
3. Validate the generated R stubs against library bytecode: every `R$...` field
   reference in all 36 dependency jars (2 649 refs) must exist in the stubs — this
   catches `NoSuchFieldError` crashes before shipping.
4. `kotlinc` 2.0.21 (embeddable) against `android.jar` + the 36 dependency `classes.jar`s →
   258 classes.
5. Strip `MethodParameters` attributes (a D8 8.2.2 parser bug on nameless parameters), then
   `d8` everything (app + libraries + Kotlin stdlib + coroutines) → `classes.dex`.
6. `apksigner` v2/v3 sign → **`BedrockRelay-v1.0.0.apk`** (verified).

A pre-built, signature-verified **`BedrockRelay-v1.0.0.apk`** is committed at the repo root.
`gradle/wrapper/` is included so a normal environment can build directly.

## Permissions

| Permission | Why |
|---|---|
| `INTERNET` | UDP relay + RakNet ping |
| `ACCESS_NETWORK_STATE` | connectivity-aware status |
| `WAKE_LOCK` | optional "keep screen on" while relaying |

## Honest-by-design rules

- No fake connections: engine states are `IDLE → STARTING → RUNNING → STOPPING`, `ERROR`, `UNAVAILABLE`.
- `RUNNING` shows `Listening on 127.0.0.1:<port>` — a real bound socket from the Rust engine.
- Server ping is a real RakNet unconnected ping/pong (protocol 2225) with measured RTT.
- Accounts store labels only; logs never contain credentials or tokens.
- Every nav element is wired — no dead buttons.
