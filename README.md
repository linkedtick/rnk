# Nibiru Mobile Client

The **Nibiru** Android main menu for a Minecraft Bedrock Relay Client, targeting
**Minecraft 1.26.66 (Protocol 2225)** — written entirely in Rust. The UI follows the
`nibiru_rust_dashboard` reference (dark charcoal + deep purple, minimalist Material
cards) and is wired to the real Microsoft auth, package detection and relay engine. The whole UI is an
[egui](https://github.com/emilk/egui)/eframe application hosted by an Android
`NativeActivity`, and the UDP relay engine is linked **in-process** — no JNI boundary,
no JSON round-trips on the hot path. All branding, artwork, and code here are original.

> **Scope:** this repository is the *client shell* — dashboard, accounts, configurations,
> settings, logs, and the relay engine. In-game ClickGUI, combat modules, and HUD
> overlays are explicitly out of scope.

## Features

- **Dashboard** — the nibiru reference layout: ⋮ overflow row (Servers, About),
  the client title, a Microsoft account card reflecting the real sign-in state
  (tap → Accounts), the Detected Application card with the **dynamically detected**
  Minecraft version, and a purple Connect button in a dedicated strip directly above
  the bottom navigation. Connect runs the real workflow — Microsoft auth →
  Minecraft installed → supported version → server configured → relay start — with
  loading/error states and repeat-request protection.
- **Accounts** — add/remove account labels (offline or Microsoft *kind*) with an
  active highlight. **No credentials or tokens are ever stored or logged** — only
  id/kind/label/timestamp.
- **Configurations** — create, edit (name/host/port/local port), load, and delete
  JSON configs persisted in the app's internal data directory. Loading a config while
  stopped prefills the dashboard target.
- **Logs** — live tail of the engine's bounded 2 000-entry log store with level filter
  chips, search, autoscroll, and clear.
- **Settings** — dark/light theme with the brand accent, status poll interval, low
  power mode, log level, autoscroll — saved on change.
- **Navigation** — fixed bottom nav with exactly four destinations
  (Dashboard / Logs / Accounts / Settings); Servers and About live in the ⋮ overflow
  menu; current screen survives process recreation via persisted state.

## Architecture

```
gui/                          # eframe/egui application (the entire UI)
├── Cargo.toml                # eframe 0.29 (glow + android-native-activity), winit 0.30
├── src/main.rs               # desktop entry point
├── src/lib.rs                # RelayApp: nibiru bottom nav + Connect strip panels,
│                             #   central content, #[no_mangle] android_main
├── src/theme.rs              # nibiru palette + vector iconography (warning,
│                             #   grass block, link, tab icons)
├── src/mc_detect.rs          # dynamic Minecraft version via PackageManager/JNI
├── assets/minecraft_icon.png # app icon for the Detected Application card
├── src/engine.rs             # EngineHandle: worker thread for start/stop/ping;
│                             #   status() is a direct in-memory Snapshot read
├── src/state.rs              # JSON persistence (accounts/configs/settings) +
│                             #   LogFeed tailing the engine's shared log store
└── src/screens/              # dashboard, accounts, configs, logs, settings

rust-engine/                  # crate "relay_engine" (rlib, linked in-process by gui)
├── src/protocol.rs           # MC 1.26.66 / protocol 2225 + RakNet constants
├── src/engine.rs             # real UDP relay: two worker threads, atomic hot-path
│                             #   counters, RakNet unconnected ping
├── src/logging.rs            # bounded 2 000-entry log store, monotonic ids
└── src/lib.rs                # legacy JNI exports (kept for bridge compatibility;
                              #   the app itself links the engine as an rlib)
```

`AndroidManifest.xml` hosts `android.app.NativeActivity` with
`android.app.lib_name = gui`, so Android loads `libgui.so` and calls `android_main`.
There is **no Kotlin/Java UI layer** — if the native library is missing the system
reports it directly; the app never fakes a state it cannot read.

### Relay performance

- **Lock-free hot path.** Packet counters are `AtomicU64`s updated with relaxed
  ordering; the state mutex is no longer touched per packet. The last client is an
  atomic packed IPv4 address, so the common single-client session never contends
  between the two forwarding threads.
- **Bounded wakeups.** Worker sockets use a 200 ms read timeout: idle cost is a
  handful of wakeups per second while `Stop` joins the threads within the same bound.
- **One buffer per thread**, allocated once (65 507 bytes, max UDP payload).
- **Honest counters.** Outbound packets/bytes count only datagrams actually
  delivered to a client.

## Build

The APK is built by GitHub Actions (`.github/workflows/build-apk.yml`):

```bash
cd gui && cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o ../app/src/main/jniLibs build --release
./gradlew :app:assembleDebug
```

ABIs: `arm64-v8a`, `armeabi-v7a`, `x86_64`. For desktop development,
`cd gui && cargo run` opens the same UI in a window.

A pre-built APK is published with release **v1.1.0** (raw link in the release notes).

## Permissions

| Permission | Why |
|---|---|
| `INTERNET` | UDP relay + RakNet ping |
| `ACCESS_NETWORK_STATE` | connectivity-aware status |
| `WAKE_LOCK` | optional keep-screen-on while relaying |

## Honest-by-design rules

- No fake connections: engine states come from a live `Snapshot` read of the native
  engine — `IDLE / STARTING / RUNNING / STOPPING / ERROR`.
- `RUNNING` shows `listening on 127.0.0.1:<port>` — a real bound socket.
- Server ping is a real RakNet unconnected ping/pong (protocol 2225) with measured RTT.
- Accounts store labels only; logs never contain credentials or tokens.
- Every nav element is wired — no dead buttons.
