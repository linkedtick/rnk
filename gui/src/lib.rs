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
            // Check on the FIRST Dashboard visit (the app opens there) —
            // starting false meant detection never ran unless the user
            // happened to switch tabs and come back.
            mc_check_pending: true,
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
                // Premium dropdown: fades/slides in without shifting the
                // page (nibiru's ⋮ menu, animated).
                let open_t = ui
                    .ctx()
                    .animate_bool(ui.id().with("overflow_menu"), self.overflow_open);
                if open_t > 0.01 {
                    let a = open_t;
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(172.0, 66.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(
                        rect,
                        9.0,
                        theme::with_alpha(theme::palette::CARD, a),
                    );
                    p.rect_stroke(
                        rect,
                        9.0,
                        egui::Stroke::new(0.7, theme::with_alpha(s.outline_variant, a)),
                    );
                    for (i, label) in ["Logs", "About Nibiru"].iter().enumerate() {
                        let row = egui::Rect::from_min_size(
                            egui::pos2(
                                rect.left() + 8.0,
                                rect.top() + 9.0 + i as f32 * 24.0,
                            ),
                            egui::vec2(rect.width() - 16.0, 24.0),
                        );
                        let r = ui.interact(
                            row,
                            ui.id().with(("overflow_item", i)),
                            egui::Sense::click(),
                        );
                        let hover = r.hovered();
                        if hover {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            p.rect_filled(
                                row,
                                7.0,
                                theme::with_alpha(
                                    theme::palette::PURPLE.gamma_multiply(0.16),
                                    a,
                                ),
                            );
                        }
                        p.text(
                            row.left_center() + egui::vec2(8.0, 0.0),
                            egui::Align2::LEFT_CENTER,
                            *label,
                            egui::FontId::proportional(13.5),
                            theme::with_alpha(
                                if hover {
                                    theme::palette::TEXT
                                } else {
                                    s.on_surface_variant
                                },
                                a,
                            ),
                        );
                        if r.clicked() {
                            if i == 0 {
                                // Logs lives in the ⋮ menu — the nav row is
                                // ProtoHax's four destinations.
                                self.tab = Tab::Logs;
                            } else {
                                self.about_open = true;
                            }
                            self.overflow_open = false;
                        }
                    }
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
                self.screen_title(ui, "Configs");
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
                // Material3 bottom navigation, ProtoHax destinations:
                // selected item = pill + icon + label, others icon only.
                let tabs = [
                    (Tab::Dashboard, "Dashboard"),
                    (Tab::Servers, "Configs"),
                    (Tab::Accounts, "Accounts"),
                    (Tab::Settings, "Settings"),
                ];
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                    let item_width = (ui.available_width()
                        - ui.spacing().item_spacing.x * 3.0)
                        / 4.0;
                    let spacing = ui.spacing().item_spacing.x;
                    let start_x = ui.cursor().left();
                    let cell_top = ui.cursor().top();
                    // M3 geometry inside the80dp bar: indicator/icon centre
                    // at28dp, selected label centre at56dp.
                    let icon_cy = cell_top + 28.0;
                    let label_cy = cell_top + 56.0;
                    let ctx = ui.ctx().clone();

                    let selected_idx = tabs.iter().position(|(t, _)| *t == self.tab);
                    let vis = ctx.animate_value_with_time(
                        ui.id().with("nav_pill_vis"),
                        if selected_idx.is_some() { 1.0 } else { 0.0 },
                        0.18,
                    );
                    if vis > 0.01 {
                        if let Some(idx) = selected_idx {
                            let target_x = start_x
                                + idx as f32 * (item_width + spacing)
                                + item_width / 2.0;
                            let cx = ctx.animate_value_with_time(
                                ui.id().with("nav_pill_x"),
                                target_x,
                                0.18,
                            );
                            let pill = egui::Rect::from_center_size(
                                egui::pos2(cx, icon_cy),
                                egui::vec2(gui_layout::PILL_W, gui_layout::PILL_H),
                            );
                            ui.painter().rect_filled(
                                pill,
                                egui::Rounding::same(16.0),
                                theme::with_alpha(theme::palette::PURPLE, vis),
                            );
                        }
                    }

                    for (i, (tab, label)) in tabs.iter().enumerate() {
                        let (item_rect, response) = ui.allocate_exact_size(
                            egui::vec2(item_width, ui.available_height()),
                            egui::Sense::click(),
                        );
                        let selected = self.tab == *tab;
                        // Smooth colour crossfade when the selection moves.
                        let t = ctx.animate_value_with_time(
                            ui.id().with(("nav_tab_sel", i)),
                            if selected { 1.0 } else { 0.0 },
                            0.18,
                        );
                        let color =
                            theme::lerp_color(theme::palette::SECONDARY, theme::palette::TEXT, t);
                        let icon_rect = egui::Rect::from_center_size(
                            egui::pos2(item_rect.center().x, icon_cy),
                            egui::vec2(24.0, 24.0),
                        );
                        theme::paint_tab_icon(ui.painter(), *tab, icon_rect, color, selected);
                        // M3: the label belongs to the selected item only.
                        if t > 0.01 {
                            ui.painter().text(
                                egui::pos2(item_rect.center().x, label_cy),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(11.5),
                                theme::with_alpha(color, t),
                            );
                        }
                        if response.clicked() {
                            self.tab = *tab;
                            self.overflow_open = false;
                        }
                        response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                });
            });
    }

    /// Extended Floating Action Button (ProtoHax): "Connect" /
    /// "Disconnect" at the bottom-end, floating above the navigation bar.
    fn connect_fab(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let nav_top = screen.bottom() - gui_layout::NAV_HEIGHT;
        let status = self.engine.status();
        let running = status.state == relay_engine::engine::EngineState::Running;
        let (label, busy) = if self.dash.busy {
            (if running { "Stopping…" } else { "Connecting…" }, true)
        } else if running {
            ("Disconnect", false)
        } else {
            ("Connect", false)
        };
        let galley = ctx.fonts(|f| {
            f.layout_no_wrap(
                label.to_string(),
                egui::FontId::proportional(14.0),
                theme::palette::TEXT,
            )
        });
        // M3 extended FAB:16dp padding,24dp icon,8dp gap, label, min width.
        let w = (16.0 + 24.0 + 8.0 + galley.size().x + 16.0).max(gui_layout::FAB_MIN_W);
        let h = gui_layout::FAB_H;
        let pos = egui::pos2(
            screen.right() - gui_layout::FAB_MARGIN - w,
            nav_top - gui_layout::FAB_MARGIN - h,
        );
        egui::Area::new(egui::Id::new("connect_fab"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
                let painter = ui.painter();
                let base = if busy {
                    theme::palette::CARD
                } else if running {
                    theme::palette::RUNNING
                } else {
                    theme::scheme().primary_container
                };
                let fill = if response.hovered() && !busy {
                    theme::lerp_color(base, theme::palette::TEXT, 0.08)
                } else {
                    base
                };
                painter.rect_filled(rect, egui::Rounding::same(16.0), fill);
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 16.0, rect.center().y - 12.0),
                    egui::vec2(24.0, 24.0),
                );
                if busy {
                    let t = ui.input(|i| i.time) as f32;
                    theme::spinner(painter, icon_rect, theme::palette::TEXT, t * 6.0);
                } else {
                    theme::link_icon(painter, icon_rect, theme::palette::TEXT);
                }
                painter.text(
                    egui::pos2(rect.left() + 48.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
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

        // Material3 shell: navigation bar flush to the bottom, content
        // above it, and the Connect FAB floating over the content.
        self.bottom_navigation(ctx);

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

        self.connect_fab(ctx);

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

        // Modal: connect failures are impossible to miss — the reported
        // bug was a Connect button that "does nothing".
        if let Some((title, body)) = self.dash.error_dialog.clone() {
            let mut open = true;
            let mut acknowledged = false;
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(egui::RichText::new(body).size(14.0));
                    ui.add_space(10.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::tonal_button(ui, "OK").clicked() {
                            acknowledged = true;
                        }
                    });
                });
            if !open || acknowledged {
                self.dash.error_dialog = None;
            }
        }

        // Repaint cadence: engine poll interval (bounded), or faster while
        // workers are visibly active.
        let mut repaint = self.store.settings.poll_interval_ms.max(250) as u64;
        if self.auth.dialog.open
            || self.net.scanning
            || self.auth.op_busy
            || self.dash.busy
            || self.overflow_open
            || self.dash.error_dialog.is_some()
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
