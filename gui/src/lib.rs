//! Rust GUI for the Bedrock Relay Client (Minecraft 1.26.66, protocol 2225).
//!
//! Built with egui + winit + eframe and hosted by Android's NativeActivity —
//! no Kotlin/Java application code anywhere in the app.
//!
//! Design language follows the Material You reference app: large top
//! app bars, surface-container cards, an extended FAB, and a pill
//! bottom navigation bar — all painted by [`theme`] with egui primitives.

pub mod auth_ui;
pub mod engine;
pub mod net_ui;
pub mod screens;
pub mod state;
pub mod theme;

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;
use screens::Tab;
use state::{LogFeed, Store};

#[cfg(target_os = "android")]
fn data_dir() -> PathBuf {
    PathBuf::from("/data/data/com.bedrockrelay.client/files")
}

#[cfg(not(target_os = "android"))]
fn data_dir() -> PathBuf {
    std::env::var("HOME")
        .map(|h| PathBuf::from(h).join(".bedrock-relay"))
        .unwrap_or_else(|_| PathBuf::from(".bedrock-relay"))
}

/// One-frame action flags: app-bar buttons set them, the active screen
/// consumes them.
#[derive(Default)]
pub struct Actions {
    pub add_account: bool,
    pub scan_lan: bool,
    pub add_server: bool,
    pub clear_logs: bool,
    pub about: bool,
}

pub struct RelayApp {
    tab: Tab,
    engine: engine::EngineHandle,
    store: Store,
    logs: LogFeed,
    dash: screens::dashboard::DashState,
    servers: screens::configs::ServersState,
    auth: auth_ui::AuthUi,
    net: net_ui::NetUi,
    logs_ui: screens::logs::LogsState,
    settings_ui: screens::settings::SettingsState,
    about_open: bool,
}

impl RelayApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = Store::load(&data_dir());
        theme::apply_theme(&cc.egui_ctx, store.settings.dark_theme);

        relay_engine::log_info!("gui", "started (rust gui)");
        let engine = engine::EngineHandle::start_worker();
        let logs = LogFeed::new();

        let auth = auth_ui::AuthUi::new(&data_dir());
        let net = net_ui::NetUi::new();

        RelayApp {
            tab: Tab::Dashboard,
            engine,
            store,
            logs,
            dash: screens::dashboard::DashState::default(),
            servers: screens::configs::ServersState::default(),
            auth,
            net,
            logs_ui: screens::logs::LogsState::default(),
            settings_ui: screens::settings::SettingsState,
            about_open: false,
        }
    }
}

impl eframe::App for RelayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll background workers first so the UI shows fresh state.
        if let Some(op) = self.engine.poll() {
            self.dash.on_op_done(op);
        }
        self.auth.poll();
        self.auth.poll_op();
        self.net.poll();

        // Android system bar inset (top): status-bar colour tint reflecting
        // the engine state (idle → background, running → accent, error → red).
        #[cfg(target_os = "android")]
        {
            let st = engine::engine().status();
            let s = theme::scheme();
            let color = match st.state {
                relay_engine::engine::EngineState::Running => egui::Color32::from_rgb(0x2A, 0x4A, 0x7F),
                relay_engine::engine::EngineState::Error => s.error_container,
                _ => s.background,
            };
            egui::TopBottomPanel::top("status_inset")
                .exact_height(26.0)
                .frame(egui::Frame::none().fill(color).inner_margin(egui::Margin::same(0.0)))
                .show(ctx, |_ui| {});
        }

        let mut flags = Actions::default();
        self.app_bar(ctx, &mut flags);

        // Material bottom navigation with a selected-state pill.
        let s = theme::scheme();
        egui::TopBottomPanel::bottom("nav")
            .frame(
                egui::Frame::none()
                    .fill(s.surface_container)
                    .inner_margin(egui::Margin::symmetric(0.0, 6.0)),
            )
            .show(ctx, |ui| {
                let total = ui.available_width();
                let n = Tab::ALL.len() as f32;
                let cell_w = total / n;
                ui.horizontal(|ui| {
                    for tab in Tab::ALL {
                        let selected = self.tab == tab;
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(cell_w, 58.0), egui::Sense::click());
                        if resp.clicked() {
                            self.tab = tab;
                        }
                        let icon_color = if selected {
                            s.on_secondary_container
                        } else {
                            s.on_surface_variant
                        };
                        let label_color = if selected { s.on_surface } else { s.on_surface_variant };
                        if selected {
                            // M3 navigation indicator pill behind the icon.
                            let pill = egui::Rect::from_center_size(
                                egui::pos2(rect.center().x, rect.top() + 16.0),
                                egui::vec2(64.0, 32.0),
                            );
                            ui.painter().rect_filled(pill, 16.0, s.secondary_container);
                        }
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + 16.0),
                            egui::vec2(24.0, 24.0),
                        );
                        theme::paint_tab_icon(ui.painter(), tab, icon_rect, icon_color);
                        ui.painter().text(
                            egui::pos2(rect.center().x, rect.top() + 36.0),
                            egui::Align2::CENTER_TOP,
                            tab.label(),
                            egui::FontId::proportional(11.0),
                            label_color,
                        );
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                12.0,
                                s.on_surface.gamma_multiply(0.06),
                            );
                        }
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().inner_margin(egui::Margin::same(0.0)))
            .show(ctx, |ui| {
                match self.tab {
                    Tab::Dashboard => self.dash.ui(
                        ui,
                        &self.engine,
                        &self.store,
                        &self.auth,
                        &mut self.tab,
                    ),
                    Tab::Servers => self.servers.ui(
                        ui,
                        &mut self.store,
                        &mut self.dash,
                        &self.engine,
                        &mut self.net,
                        &mut flags,
                        &mut self.tab,
                    ),
                    Tab::Accounts => screens::accounts::ui(ui, &mut self.auth, &mut flags),
                    Tab::Logs => {
                        if flags.clear_logs {
                            self.logs.clear_view();
                        }
                        self.logs_ui.ui(ui, &mut self.logs, &self.store.settings);
                    }
                    Tab::Settings => {
                        self.settings_ui.ui(ui, ctx, &mut self.store);
                    }
                }
            });

        if flags.about {
            self.about_open = true;
        }
        if self.about_open {
            let mut open = self.about_open;
            egui::Window::new("About")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Bedrock Relay Client — a real Rust client core with a Material \
                             design GUI for Minecraft 1.26.66 (protocol 2225).",
                        )
                        .size(14.0),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Microsoft sign-in, LAN discovery, RakNet pings and token storage \
                             are implemented natively in Rust.",
                        )
                        .weak()
                        .size(13.0),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Version").weak());
                        ui.label(env!("CARGO_PKG_VERSION"));
                    });
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("License").weak());
                        ui.label("MIT");
                    });
                });
            self.about_open = open;
        }

        // Repaint cadence: engine poll interval (bounded), or faster while
        // workers are visibly active.
        let mut repaint = self.store.settings.poll_interval_ms.max(250) as u64;
        if self.auth.dialog.open || self.net.scanning || self.auth.op_busy {
            repaint = repaint.min(400);
        }
        ctx.request_repaint_after(Duration::from_millis(repaint));
    }
}

impl RelayApp {
    /// Large Material top app bar: big title plus per-screen actions.
    fn app_bar(&mut self, ctx: &egui::Context, flags: &mut Actions) {
        let s = theme::scheme();
        let title = match self.tab {
            Tab::Dashboard => "Bedrock Relay Client",
            other => other.label(),
        };
        egui::TopBottomPanel::top("appbar")
            .frame(
                egui::Frame::none()
                    .fill(s.background)
                    .inner_margin(egui::Margin::symmetric(18.0, 12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(title).strong().size(26.0).color(s.on_background));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match self.tab {
                            Tab::Dashboard => {
                                if theme::icon_button(ui, theme::ActionIcon::Dots).clicked() {
                                    flags.about = true;
                                }
                            }
                            Tab::Servers => {
                                if theme::icon_button(ui, theme::ActionIcon::Add).clicked() {
                                    flags.add_server = true;
                                }
                                if theme::icon_button(ui, theme::ActionIcon::Refresh).clicked() {
                                    flags.scan_lan = true;
                                }
                            }
                            Tab::Accounts => {
                                if theme::icon_button(ui, theme::ActionIcon::Add).clicked() {
                                    flags.add_account = true;
                                }
                            }
                            Tab::Logs => {
                                if theme::icon_button(ui, theme::ActionIcon::Clear).clicked() {
                                    flags.clear_logs = true;
                                }
                            }
                            Tab::Settings => {}
                        }
                    });
                });
            });
    }
}

/// Desktop entry point (development/testing).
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
