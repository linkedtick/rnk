//! Rust GUI for the Bedrock Relay Client (Minecraft 1.26.66, protocol 2225).
//!
//! Built with egui + winit + eframe and hosted by Android's NativeActivity —
//! no Kotlin/Java application code anywhere in the app.
//!
//! Layout follows the reference design: a large title header with an
//! overflow menu, surface-container cards, a floating Connect button that
//! always sits above the bottom navigation, and a four-destination pill
//! navigation bar.

pub mod auth_ui;
pub mod engine;
pub mod mc_detect;
pub mod net_ui;
pub mod screens;
pub mod state;
pub mod theme;

use std::path::PathBuf;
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
    /// Overflow (⋮) menu state: open flag + anchor position.
    overflow_open: bool,
    overflow_pos: Option<egui::Pos2>,
    /// Cached result of the dynamic Minecraft installation check.
    mc_version: Option<String>,
    mc_check_pending: bool,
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

        // First dynamic Minecraft check happens on the first Dashboard frame.
        let mc_version = mc_detect::minecraft_version();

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
            overflow_open: false,
            overflow_pos: None,
            mc_version,
            mc_check_pending: false,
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

        // Re-check the installed Minecraft version every time the
        // Dashboard is (re-)opened — dynamic, never hardcoded.
        if self.tab == Tab::Dashboard {
            if self.mc_check_pending {
                self.mc_version = mc_detect::minecraft_version();
                self.mc_check_pending = false;
            }
        } else {
            self.mc_check_pending = true;
        }

        // Android system bar inset (top): status-bar colour tint reflecting
        // the engine state (idle → background, running → accent, error → red).
        #[cfg(target_os = "android")]
        {
            let st = engine::engine().status();
            let s = theme::scheme();
            let color = match st.state {
                relay_engine::engine::EngineState::Running => {
                    egui::Color32::from_rgb(0x2A, 0x4A, 0x7F)
                }
                relay_engine::engine::EngineState::Error => s.error_container,
                _ => s.background,
            };
            egui::TopBottomPanel::top("status_inset")
                .exact_height(26.0)
                .frame(egui::Frame::none().fill(color).inner_margin(egui::Margin::same(0.0)))
                .show(ctx, |_ui| {});
        }

        self.app_bar(ctx);

        // Fixed bottom navigation: four destinations, pill indicator.
        let s = theme::scheme();
        egui::TopBottomPanel::bottom("nav")
            .frame(
                egui::Frame::none()
                    .fill(s.surface_container)
                    .inner_margin(egui::Margin::symmetric(0.0, 6.0)),
            )
            .show(ctx, |ui| {
                let total = ui.available_width();
                let cell_w = gui_layout::nav_cell_width(total, Tab::ALL.len());
                ui.horizontal(|ui| {
                    for tab in Tab::ALL {
                        let selected = self.tab == tab;
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(cell_w, 52.0), egui::Sense::click());
                        if resp.clicked() {
                            self.tab = tab;
                        }
                        if selected {
                            // Purple selection pill behind the icon.
                            let pill = egui::Rect::from_center_size(
                                egui::pos2(rect.center().x, rect.top() + 15.0),
                                egui::vec2(64.0, 32.0),
                            );
                            ui.painter().rect_filled(pill, 16.0, s.primary_container);
                        }
                        let icon_color = if selected {
                            s.on_primary_container
                        } else {
                            s.on_surface_variant
                        };
                        let label_color = if selected { s.on_surface } else { s.on_surface_variant };
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + 15.0),
                            egui::vec2(24.0, 24.0),
                        );
                        theme::paint_tab_icon(ui.painter(), tab, icon_rect, icon_color);
                        ui.painter().text(
                            egui::pos2(rect.center().x, rect.top() + 34.0),
                            egui::Align2::CENTER_TOP,
                            tab.label(),
                            egui::FontId::proportional(11.0),
                            label_color,
                        );
                        if resp.hovered() {
                            ui.painter().rect_filled(rect, 12.0, s.on_surface.gamma_multiply(0.06));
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
                        &mut self.store,
                        &self.auth,
                        &mut self.tab,
                        self.mc_version.as_deref(),
                    ),
                    Tab::Servers => self.servers.ui(
                        ui,
                        &mut self.store,
                        &mut self.dash,
                        &self.engine,
                        &mut self.net,
                        &self.auth,
                        &mut self.tab,
                        self.mc_version.as_deref(),
                    ),
                    Tab::Accounts => screens::accounts::ui(ui, &mut self.auth),
                    Tab::Logs => {
                        self.logs_ui.ui(ui, &mut self.logs, &self.store.settings);
                    }
                    Tab::Settings => {
                        self.settings_ui.ui(ui, ctx, &mut self.store);
                    }
                }
            });

        self.overflow_menu(ctx);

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
        if self.auth.dialog.open
            || self.net.scanning
            || self.auth.op_busy
            || self.dash.busy
            || self.overflow_open
        {
            repaint = repaint.min(300);
        }
        ctx.request_repaint_after(Duration::from_millis(repaint));
    }
}

impl RelayApp {
    /// Header: overflow menu button on its own row, large title beneath —
    /// the reference app's compact two-row app bar.
    fn app_bar(&mut self, ctx: &egui::Context) {
        let s = theme::scheme();
        let title = match self.tab {
            Tab::Dashboard => "Bedrock Relay Client",
            other => other.label(),
        };
        let mut dots: Option<egui::Rect> = None;
        egui::TopBottomPanel::top("appbar")
            .frame(
                egui::Frame::none()
                    .fill(s.background)
                    .inner_margin(egui::Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = theme::icon_button(ui, theme::ActionIcon::Dots);
                    if resp.clicked() {
                        self.overflow_open = !self.overflow_open;
                    }
                    dots = Some(resp.rect);
                });
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(title)
                        .strong()
                        .size(27.0)
                        .color(s.on_background),
                );
            });
        if let Some(rect) = dots {
            self.overflow_pos = Some(rect.left_bottom() + egui::vec2(0.0, 8.0));
        }
    }

    /// Overflow (⋮) popup: Servers + About.
    fn overflow_menu(&mut self, ctx: &egui::Context) {
        if !self.overflow_open {
            return;
        }
        let Some(anchor) = self.overflow_pos else {
            self.overflow_open = false;
            return;
        };
        let s = theme::scheme();
        let size = egui::vec2(196.0, 92.0);
        // Right-aligned under the ⋮ button, never overflowing the screen.
        let origin = egui::pos2(
            (ctx.screen_rect().right() - 14.0 - size.x).max(8.0),
            anchor.y,
        );
        let rect = egui::Rect::from_min_size(origin, size);

        // Click outside closes the menu.
        let clicked = ctx.input(|i| i.pointer.any_click());
        if clicked {
            if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                if !rect.contains(p) {
                    self.overflow_open = false;
                    return;
                }
            }
        }

        egui::Area::new(egui::Id::new("overflow_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(origin)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(s.surface_container_high)
                    .rounding(12.0)
                    .inner_margin(egui::Margin::symmetric(8.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(size.x - 16.0);
                        if theme::text_button(ui, "Servers").clicked() {
                            self.tab = Tab::Servers;
                            self.overflow_open = false;
                        }
                        if theme::text_button(ui, "About").clicked() {
                            self.about_open = true;
                            self.overflow_open = false;
                        }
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
