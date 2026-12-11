//! Bedrock Relay Client — Rust GUI.
//!
//! The whole application UI runs in this crate: eframe/egui renders it and
//! the relay engine is linked in-process (no JNI/JSON round-trips). On
//! Android the package hosts a NativeActivity that loads `libgui.so` and
//! calls [`android_main`].

pub mod engine;
pub mod screens;
pub mod state;

use eframe::egui;
use screens::Tab;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Directory for JSON state. Set from the Android activity before the UI
/// starts; falls back to `./gui_data` on desktop.
pub fn data_dir() -> &'static PathBuf {
    DATA_DIR.get_or_init(|| {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("gui_data")
    })
}

pub struct RelayApp {
    tab: Tab,
    engine: engine::EngineHandle,
    store: state::Store,
    logs: state::LogFeed,
    dash: screens::dashboard::DashState,
    accounts: screens::accounts::AccountsState,
    configs: screens::configs::ConfigsState,
    logs_ui: screens::logs::LogsState,
    settings_ui: screens::settings::SettingsState,
}

impl RelayApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = state::Store::load(data_dir());
        screens::settings::apply_theme(&cc.egui_ctx, store.settings.dark_theme);

        let engine = engine::EngineHandle::start_worker();
        relay_engine::logging::logs().push(
            "info",
            "gui",
            "Bedrock Relay Client started (Minecraft 1.26.66, protocol 2225)",
        );

        RelayApp {
            tab: Tab::Dashboard,
            engine,
            store,
            logs: state::LogFeed::new(),
            dash: screens::dashboard::DashState::default(),
            accounts: screens::accounts::AccountsState::default(),
            configs: screens::configs::ConfigsState::default(),
            logs_ui: screens::logs::LogsState::default(),
            settings_ui: screens::settings::SettingsState,
        }
    }
}

impl eframe::App for RelayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Keep engine completions and log lines flowing while visible.
        if let Some(done) = self.engine.poll() {
            self.dash.on_op_done(done);
        }

        // Reserve space at the top so content clears the Android status bar.
        #[cfg(target_os = "android")]
        egui::TopBottomPanel::top("status_inset").show(ctx, |ui| {
            ui.set_height(26.0);
        });

        // Header
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Bedrock Relay Client").strong().size(16.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("1.26.66 · P2225")
                            .weak()
                            .size(12.0)
                            .monospace(),
                    );
                });
            });
        });

        // Bottom navigation
        egui::TopBottomPanel::bottom("nav").show(ctx, |ui| {
            ui.horizontal(|ui| {
                for tab in Tab::ALL {
                    ui.selectable_value(&mut self.tab, tab, tab.label());
                }
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Dashboard => {
                self.dash.ui(ui, &self.engine, &self.store.configs);
            }
            Tab::Accounts => {
                self.accounts.ui(ui, &mut self.store);
            }
            Tab::Configs => {
                self.configs.ui(ui, &mut self.store, &mut self.dash);
            }
            Tab::Logs => {
                self.logs_ui.ui(ui, &mut self.logs, &self.store.settings);
            }
            Tab::Settings => {
                self.settings_ui.ui(ui, ctx, &mut self.store);
            }
        });

        // ~2.5 fps idle refresh keeps status counters, logs, and pending
        // operations live without spinning the CPU.
        ctx.request_repaint_after(Duration::from_millis(400));
    }
}

/// Desktop entry (development/testing).
pub fn run_desktop() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([430.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Bedrock Relay Client",
        options,
        Box::new(|cc| Ok(Box::new(RelayApp::new(cc)))),
    )
}

/// NativeActivity entry point — resolved from libgui.so by Android.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_min_level(log::Level::Info),
    );
    if let Some(dir) = app.internal_data_path() {
        let _ = DATA_DIR.set(dir);
    }
    // eframe 0.29 has no `android_app` field: the app reaches winit through
    // the event-loop builder hook (the AndroidApp is not global state).
    let options = eframe::NativeOptions {
        event_loop_builder: Some(Box::new(move |builder| {
            use winit::platform::android::EventLoopBuilderExtAndroid;
            builder.with_android_app(app);
        })),
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Bedrock Relay Client",
        options,
        Box::new(|cc| Ok(Box::new(RelayApp::new(cc)))),
    ) {
        log::error!("eframe failed: {err}");
    }
}
