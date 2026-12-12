//! Nibiru Mobile Client — Rust GUI (egui + winit + eframe on Android's
//! NativeActivity, no Kotlin/Java application code anywhere).
//!
//! Structure follows the supplied `nibiru_rust_dashboard` source: a bottom
//! navigation panel (Dashboard / Logs / Accounts / Settings), a dedicated
//! Connect strip directly above it, and a central content panel — while
//! keeping the real Microsoft auth, PackageManager detection and relay
//! workflow behind every visible state.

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

/// Client name shown as the Dashboard title (from the nibiru source).
pub const CLIENT_NAME: &str = "Nibiru Mobile Client";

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
    /// Overflow (⋮) menu open flag (nibiru `show_overflow`).
    overflow_open: bool,
    /// Cached result of the dynamic Minecraft installation check.
    mc_version: Option<String>,
    mc_check_pending: bool,
    /// The Minecraft launcher icon loaded from `assets/minecraft_icon.png`
    /// (nibiru texture block); falls back to the vector grass block.
    minecraft_texture: Option<egui::TextureHandle>,
}

impl RelayApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let store = Store::load(&data_dir());
        theme::apply_theme(&cc.egui_ctx, store.settings.dark_theme);

        relay_engine::log_info!("gui", "started (nibiru rust gui)");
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
            mc_version,
            mc_check_pending: false,
            minecraft_texture: None,
        }
    }

    /// The central content panel (nibiru `update` body): Dashboard gets the
    /// ⋮ row, the big title, the overflow frame and the two cards; every
    /// other destination gets its title above the existing screen.
    fn central_ui(&mut self, ui: &mut egui::Ui) {
        let s = theme::scheme();
        match self.tab {
            Tab::Dashboard => {
                // Overflow row (nibiru): dots button on its own row above
                // the title.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::click());
                        // Vertical three-dots glyph (drawn, not a font
                        // character, so it renders on every device font).
                        let c = rect.center();
                        for dy in [-7.0f32, 0.0, 7.0] {
                            ui.painter().circle_filled(
                                egui::pos2(c.x, c.y + dy),
                                2.4,
                                s.on_surface_variant,
                            );
                        }
                        if resp.clicked() {
                            self.overflow_open = !self.overflow_open;
                        }
                        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    });
                });
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(CLIENT_NAME)
                        .font(egui::FontId::proportional(25.0))
                        .strong()
                        .color(s.on_surface),
                );
                if self.overflow_open {
                    // Inline dropdown (nibiru style): Servers + About.
                    egui::Frame::none()
                        .fill(theme::palette::CARD)
                        .rounding(9.0)
                        .inner_margin(egui::Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(150.0);
                            if theme::text_button(ui, "Servers").clicked() {
                                self.tab = Tab::Servers;
                                self.overflow_open = false;
                            }
                            if theme::text_button(ui, "About Nibiru").clicked() {
                                self.about_open = true;
                                self.overflow_open = false;
                            }
                        });
                }
                ui.add_space(12.0); // + card()'s10 =22 (nibiru spacing)
                let texture = self.minecraft_texture.as_ref();
                self.dash.ui(
                    ui,
                    &self.engine,
                    &mut self.store,
                    &self.auth,
                    &mut self.tab,
                    self.mc_version.as_deref(),
                    texture,
                );
            }
            Tab::Servers => {
                self.screen_title(ui, "Servers");
                self.servers.ui(
                    ui,
                    &mut self.store,
                    &mut self.dash,
                    &self.engine,
                    &mut self.net,
                    &self.auth,
                    &mut self.tab,
                    self.mc_version.as_deref(),
                );
            }
            Tab::Accounts => {
                self.screen_title(ui, "Accounts");
                screens::accounts::ui(ui, &mut self.auth);
            }
            Tab::Logs => {
                self.screen_title(ui, "Logs");
                self.logs_ui.ui(ui, &mut self.logs, &self.store.settings);
            }
            Tab::Settings => {
                self.screen_title(ui, "Settings");
                let ctx = ui.ctx().clone();
                self.settings_ui.ui(ui, &ctx, &mut self.store);
            }
        }
    }

    fn screen_title(&self, ui: &mut egui::Ui, title: &str) {
        ui.label(
            egui::RichText::new(title)
                .font(egui::FontId::proportional(25.0))
                .strong()
                .color(theme::scheme().on_surface),
        );
        ui.add_space(18.0);
    }

    /// Nibiru bottom navigation: four equal cells, purple pill, custom
    /// icons, fixed at the bottom of the screen.
    fn bottom_navigation(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bottom_navigation")
            .exact_height(gui_layout::NAV_HEIGHT)
            .frame(egui::Frame::none().fill(theme::palette::NAV).inner_margin(
                egui::Margin {
                    left: gui_layout::NAV_MARGIN.0,
                    right: gui_layout::NAV_MARGIN.1,
                    top: gui_layout::NAV_MARGIN.2,
                    bottom: gui_layout::NAV_MARGIN.3,
                },
            ))
            .show(ctx, |ui| {
                let tabs = [
                    (Tab::Dashboard, "Dashboard"),
                    (Tab::Logs, "Logs"),
                    (Tab::Accounts, "Accounts"),
                    (Tab::Settings, "Settings"),
                ];
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let item_width = (ui.available_width()
                        - ui.spacing().item_spacing.x * 3.0)
                        / 4.0;
                    for (tab, label) in tabs {
                        let (item_rect, response) = ui.allocate_exact_size(
                            egui::vec2(item_width, 78.0),
                            egui::Sense::click(),
                        );
                        let selected = self.tab == tab;
                        let color = if selected {
                            theme::palette::TEXT
                        } else {
                            theme::palette::SECONDARY
                        };
                        if selected {
                            let pill = egui::Rect::from_center_size(
                                egui::pos2(item_rect.center().x, item_rect.top() + 16.0),
                                egui::vec2(gui_layout::PILL_W, gui_layout::PILL_H),
                            );
                            ui.painter().rect_filled(
                                pill,
                                egui::Rounding::same(20.0),
                                theme::palette::PURPLE,
                            );
                        }
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(item_rect.center().x, item_rect.top() + 16.0),
                            egui::vec2(28.0, 28.0),
                        );
                        theme::paint_tab_icon(ui.painter(), tab, icon_rect, color, selected);
                        ui.painter().text(
                            egui::pos2(item_rect.center().x, item_rect.top() + 44.0),
                            egui::Align2::CENTER_CENTER,
                            label,
                            egui::FontId::proportional(11.5),
                            color,
                        );
                        if response.clicked() {
                            self.tab = tab;
                            self.overflow_open = false;
                        }
                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
            });
    }

    /// Nibiru Connect strip: its own panel directly above the navigation,
    /// button aligned bottom-right, wired to the real connect workflow.
    fn connect_strip(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("connect_action")
            .exact_height(gui_layout::STRIP_HEIGHT)
            .frame(egui::Frame::none().fill(theme::palette::BACKGROUND).inner_margin(
                egui::Margin {
                    left: gui_layout::STRIP_MARGIN.0,
                    right: gui_layout::STRIP_MARGIN.1,
                    top: gui_layout::STRIP_MARGIN.2,
                    bottom: gui_layout::STRIP_MARGIN.3,
                },
            ))
            .show(ctx, |ui| {
                let status = self.engine.status();
                let running =
                    status.state == relay_engine::engine::EngineState::Running;
                let text = if self.dash.busy {
                    if running { "Stopping…" } else { "Connecting…" }
                } else if running {
                    "Disconnect"
                } else {
                    "Connect"
                };
                // Wrap-content width (nibiru minimum105, grows for longer
                // labels).
                let galley = ui.ctx().fonts(|f| {
                    f.layout_no_wrap(
                        text.to_string(),
                        egui::FontId::proportional(14.0),
                        theme::palette::TEXT,
                    )
                });
                let button_w = (46.0 + galley.size().x + 12.0).max(gui_layout::BUTTON_MIN_W);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(button_w, gui_layout::BUTTON_H),
                        egui::Sense::click(),
                    );
                    let painter = ui.painter();
                    let hovered = response.hovered() && !self.dash.busy;
                    let fill = if hovered {
                        egui::Color32::from_rgb(
                            (theme::palette::PURPLE.r() as u16 + 16).min(255) as u8,
                            (theme::palette::PURPLE.g() as u16 + 16).min(255) as u8,
                            (theme::palette::PURPLE.b() as u16 + 16).min(255) as u8,
                        )
                    } else {
                        theme::palette::PURPLE
                    };
                    painter.rect_filled(rect, egui::Rounding::same(17.0), fill);

                    let icon_rect = egui::Rect::from_min_size(
                        egui::pos2(rect.left() + 15.0, rect.top() + 10.0),
                        egui::vec2(26.0, 24.0),
                    );
                    if self.dash.busy {
                        let t = ui.input(|i| i.time) as f32;
                        theme::spinner(painter, icon_rect, theme::palette::TEXT, t * 6.0);
                    } else {
                        theme::link_icon(painter, icon_rect, theme::palette::TEXT);
                    }
                    painter.text(
                        egui::pos2(rect.left() + 46.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        text,
                        egui::FontId::proportional(14.0),
                        theme::palette::TEXT,
                    );

                    if response.clicked() && !self.dash.busy {
                        if running {
                            self.dash.submit_stop(&self.engine);
                        } else {
                            self.dash.try_connect(
                                &self.engine,
                                &mut self.store,
                                &self.auth,
                                self.mc_version.as_deref(),
                            );
                        }
                    }
                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                });
            });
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

        // Minecraft launcher icon (nibiru texture block): decode the PNG
        // once; the Detected Application card falls back to the vector
        // grass block while it loads.
        if self.minecraft_texture.is_none() {
            if let Ok(decoded) =
                image::load_from_memory(include_bytes!("../assets/minecraft_icon.png"))
            {
                let rgba = decoded.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let pixels = rgba.as_flat_samples();
                let color_image =
                    egui::ColorImage::from_rgba_unmultiplied(size, pixels.as_slice());
                self.minecraft_texture = Some(ctx.load_texture(
                    "minecraft-app-icon",
                    color_image,
                    egui::TextureOptions::LINEAR,
                ));
            }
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

        // Bottom stack in nibiru order: navigation first (flush to the
        // screen bottom), then the Connect strip directly above it.
        self.bottom_navigation(ctx);
        self.connect_strip(ctx);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme::palette::BACKGROUND)
                    .inner_margin(egui::Margin {
                        left: gui_layout::CONTENT_MARGIN.0,
                        right: gui_layout::CONTENT_MARGIN.1,
                        top: gui_layout::CONTENT_MARGIN.2,
                        bottom: gui_layout::CONTENT_MARGIN.3,
                    }),
            )
            .show(ctx, |ui| self.central_ui(ui));

        if self.about_open {
            let mut open = self.about_open;
            egui::Window::new("About Nibiru")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Nibiru Mobile Client — a real Rust client core with a Material \\
                             design GUI for Minecraft 1.26.66 (protocol 2225).",
                        )
                        .size(14.0),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "Microsoft sign-in, LAN discovery, RakNet pings and token storage \\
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

/// Desktop entry point (development/testing).
pub fn run_desktop() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([430.0, 820.0]),
        ..Default::default()
    };
    eframe::run_native(
        CLIENT_NAME,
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
        CLIENT_NAME,
        options,
        Box::new(|cc| Ok(Box::new(RelayApp::new(cc)))),
    ) {
        log::error!("eframe failed: {err}");
    }
}
