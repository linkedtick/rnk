//! Nibiru Mobile Client — Rust GUI (egui + winit + eframe on Android's
//! NativeActivity, no Kotlin/Java application code anywhere).
//!
//! Structure follows the supplied `nibiru_rust_dashboard` source: a bottom
//! navigation panel (Dashboard / Logs / Accounts / Settings), a dedicated
//! Connect strip directly above it, and a central content panel — while
//! keeping the real Microsoft auth, PackageManager detection and relay
//! workflow behind every visible state.

pub mod auth_ui;
pub mod dynamic_theme;
pub mod engine;
pub mod mc_detect;
pub mod modules;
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
    /// ProtoHax-style Modules menu (dim + centered card overlay).
    modules_open: bool,
    /// Selected rail category inside the Modules menu.
    modules_cat: usize,
    /// Expanded module row (shows its settings, if any).
    module_expanded: Option<&'static str>,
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
            settings_ui: screens::settings::SettingsState::default(),
            about_open: false,
            overflow_open: false,
            modules_open: false,
            modules_cat: 0,
            module_expanded: None,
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
                // ProtoHax `LargeTopAppBar`: the title and the ⋮ action
                // share ONE top row (nibiru stacked them on two rows).
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(CLIENT_NAME)
                            .font(egui::FontId::proportional(25.0))
                            .strong()
                            .color(s.on_surface),
                    );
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

                        // One-tap shortcut to the Modules (ProtoHax-style)
                        // menu, so it does not take two taps through the
                        // overflow menu.
                        let (mrect, mresp) =
                            ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::click());
                        let mc = mrect.center();
                        ui.painter().rect_filled(mrect, 8.0, s.primary_container);
                        ui.painter().text(
                            mc,
                            egui::Align2::CENTER_CENTER,
                            "M",
                            egui::FontId::proportional(16.0),
                            s.on_primary_container,
                        );
                        if mresp.clicked() {
                            self.modules_open = true;
                            self.module_expanded = None;
                        }
                        mresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    });
                });
                ui.add_space(12.0);
                // Premium dropdown: fades/slides in without shifting the
                // page (nibiru's ⋮ menu, animated).
                let open_t = ui
                    .ctx()
                    .animate_bool(ui.id().with("overflow_menu"), self.overflow_open);
                if open_t > 0.01 {
                    let a = open_t;
                    let items = ["Logs", "Modules", "About"];
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(172.0, 18.0 + items.len() as f32 * 24.0),
                        egui::Sense::hover(),
                    );
                    let p = ui.painter();
                    p.rect_filled(
                        rect,
                        9.0,
                        theme::with_alpha(s.surface_container_high, a),
                    );
                    p.rect_stroke(
                        rect,
                        9.0,
                        egui::Stroke::new(0.7, theme::with_alpha(s.outline_variant, a)),
                    );
                    for (i, label) in items.iter().enumerate() {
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
                            match i {
                                // Logs lives in the ⋮ menu — the nav row is
                                // ProtoHax's four destinations.
                                0 => self.tab = Tab::Logs,
                                1 => {
                                    self.modules_open = true;
                                    self.module_expanded = None;
                                }
                                _ => self.about_open = true,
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
            .frame(egui::Frame::none().fill(theme::scheme().surface_container).inner_margin(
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

                    let s = theme::scheme();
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
                                theme::with_alpha(s.secondary_container, vis),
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
                        // M3 NavigationBar: unselected = onSurfaceVariant,
                        // selected = onSecondaryContainer (both dynamic).
                        let color = theme::lerp_color(
                            s.on_surface_variant,
                            s.on_secondary_container,
                            t,
                        );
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
                theme::scheme().on_surface,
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
                // ProtoHax FAB: primaryContainer idle / tertiaryContainer
                // connected (both dynamic), CARD while busy.
                let base = if busy {
                    theme::scheme().surface_container_high
                } else if running {
                    theme::scheme().tertiary_container
                } else {
                    theme::scheme().primary_container
                };
                let fill = if response.hovered() && !busy {
                    theme::lerp_color(base, theme::scheme().on_surface, 0.08)
                } else {
                    base
                };
                painter.rect_filled(rect, egui::Rounding::same(16.0), fill);
                let icon_rect = egui::Rect::from_min_size(
                    egui::pos2(rect.left() + 16.0, rect.center().y - 12.0),
                    egui::vec2(24.0, 24.0),
                );
                let content = if busy {
                    theme::scheme().on_surface
                } else if running {
                    theme::scheme().on_tertiary_container
                } else {
                    theme::scheme().on_primary_container
                };
                if busy {
                    let t = ui.input(|i| i.time) as f32;
                    theme::spinner(painter, icon_rect, content, t * 6.0);
                } else {
                    theme::link_icon(painter, icon_rect, content);
                }
                painter.text(
                    egui::pos2(rect.left() + 48.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    label,
                    egui::FontId::proportional(14.0),
                    content,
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

impl RelayApp {
    /// ProtoHax's in-game `ConfigureMenu`, ported to an in-app overlay:
    /// a dimmed backdrop (tap to dismiss), a centered surface card with a
    /// category rail on the left and a `secondaryContainer` panel of
    /// module rows (name + M3 switch) on the right. Every switch writes a
    /// real setting consumed by the engine/launch paths.
    fn modules_ui(&mut self, ctx: &egui::Context) {
        if !self.modules_open {
            return;
        }
        let s = theme::scheme();
        let screen = ctx.screen_rect();

        // Dimmed backdrop — clicking it closes the menu (ProtoHax's
        // `clickableNoRipple { visibility = false }`).
        egui::Area::new(egui::Id::new("modules_dim"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.left_top())
            .show(ctx, |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    egui::Color32::from_rgba_premultiplied(0, 0, 0, 130),
                );
                if resp.clicked() {
                    self.modules_open = false;
                    self.module_expanded = None;
                }
            });

        let w = (screen.width() * 0.8).max(300.0);
        let h = screen.height() * 0.9;
        let origin = egui::pos2(
            screen.center().x - w / 2.0,
            screen.center().y - h / 2.0,
        );
        egui::Area::new(egui::Id::new("modules_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(origin)
            .show(ctx, |ui| {
                // The card background swallows taps without acting — the
                // dim layer behind it owns dismissal (ProtoHax's
                // `clickableNoRipple { }` no-op on the menu card).
                let (outer, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
                let p = ui.painter();
                // Outer card: `surface`,12dp corners (ConfigureMenu Card).
                p.rect_filled(outer, 12.0, s.surface);

                // Left rail (NavigationRail): categories, vertically centered.
                let rail_w = 82.0f32;
                let cats = modules::categories();
                let item_h = 54.0f32;
                let total = cats.len() as f32 * item_h;
                let rail_top = outer.center().y - total / 2.0;
                // Right panel: `secondaryContainer` module list.
                let panel = egui::Rect::from_min_max(
                    egui::pos2(outer.left() + rail_w, outer.top()),
                    outer.max,
                );
                p.rect_filled(panel, 12.0, s.secondary_container);

                let cat = cats.get(self.modules_cat).copied().unwrap_or("Relay");
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .max_height(panel.height() - 8.0)
                    .show(ui, |ui| {
                        ui.set_min_width(panel.width() - 30.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(10.0);
                        for m in modules::MODULES.iter().filter(|m| m.category == cat) {
                            let expanded = self.module_expanded == Some(m.id);
                            let row_h = if expanded { 58.0 } else { 48.0 };
                            // Panel starts right of the rail: rows get a
                            // 15dp inset inside it (ProtoHax `padding(15,7)`).
                            let (row, _) = ui.allocate_exact_size(
                                egui::vec2(
                                    (ui.available_width() - rail_w - 30.0).max(120.0),
                                    row_h,
                                ),
                                egui::Sense::hover(),
                            );
                            let row = row.translate(egui::vec2(rail_w + 15.0, 0.0));
                            // Row fill: inversePrimary collapsed, primary
                            // expanded (animated in Compose; instant here).
                            let fill = if expanded { s.primary } else { s.inverse_primary };
                            ui.painter().rect_filled(row, 12.0, fill);
                            let text_col = theme::contrast_text(fill);
                            ui.painter().text(
                                egui::pos2(row.left() + 13.0, row.center().y),
                                egui::Align2::LEFT_CENTER,
                                m.name,
                                egui::FontId::proportional(14.5),
                                text_col,
                            );
                            // M3 switch (52×32) on the right.
                            let sw = egui::Rect::from_center_size(
                                egui::pos2(row.right() - 13.0 - 26.0, row.center().y),
                                egui::vec2(52.0, 32.0),
                            );
                            let checked = modules::get(&self.store.settings, m.id);
                            let sw_resp = ui.interact(
                                sw,
                                ui.id().with(("module_switch", m.id)),
                                egui::Sense::click(),
                            );
                            let track = if checked {
                                s.primary
                            } else {
                                theme::lerp_color(s.surface, s.outline, 0.6)
                            };
                            ui.painter().rect_filled(sw, 16.0, track);
                            let thumb_c = if checked {
                                sw.right() - 16.0
                            } else {
                                sw.left() + 16.0
                            };
                            ui.painter().circle_filled(
                                egui::pos2(thumb_c, sw.center().y),
                                10.0,
                                if checked { s.on_primary } else { s.outline },
                            );
                            if sw_resp.clicked() {
                                let next = !checked;
                                modules::set(&mut self.store.settings, m.id, next);
                                self.store.save_settings();
                                relay_engine::log_info!(
                                    "gui",
                                    "module {} = {next}",
                                    m.id
                                );
                            }
                            if sw_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            // Row click expands/collapses (ProtoHax card
                            // onClick) — unless the switch took the click.
                            let row_resp = ui.interact(
                                row,
                                ui.id().with(("module_row", m.id)),
                                egui::Sense::click(),
                            );
                            if row_resp.clicked() && !sw_resp.clicked() {
                                self.module_expanded =
                                    if expanded { None } else { Some(m.id) };
                            }
                            if row_resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            // ProtoHax rows:15,7 padding →14dp gap.
                            ui.add_space(14.0);
                        }
                        ui.add_space(10.0);
                    });
                for (i, cat) in cats.iter().enumerate() {
                    let cell = egui::Rect::from_min_size(
                        egui::pos2(outer.left() + (rail_w - 64.0) / 2.0, rail_top + i as f32 * item_h),
                        egui::vec2(64.0, item_h - 4.0),
                    );
                    let selected = self.modules_cat == i;
                    let icon_c = egui::pos2(cell.center().x, cell.top() + 18.0);
                    if selected {
                        // M3 rail indicator: secondaryContainer pill behind
                        // the icon.
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(icon_c, egui::vec2(56.0, 32.0)),
                            egui::Rounding::same(16.0),
                            s.secondary_container,
                        );
                    }
                    let icon_rect = egui::Rect::from_center_size(icon_c, egui::vec2(22.0, 22.0));
                    let tint = if selected {
                        s.on_secondary_container
                    } else {
                        s.on_surface_variant
                    };
                    match *cat {
                        "Relay" => theme::link_icon(ui.painter(), icon_rect, tint),
                        _ => theme::grass_block_icon(ui.painter(), icon_rect),
                    }
                    ui.painter().text(
                        egui::pos2(cell.center().x, cell.bottom() - 8.0),
                        egui::Align2::CENTER_CENTER,
                        *cat,
                        egui::FontId::proportional(10.5),
                        if selected { s.on_surface } else { s.on_surface_variant },
                    );
                    let resp = ui.interact(
                        cell,
                        ui.id().with(("module_cat", i)),
                        egui::Sense::click(),
                    );
                    if resp.clicked() {
                        self.modules_cat = i;
                        self.module_expanded = None;
                    }
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
            });
    }
}

impl eframe::App for RelayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poll background workers first so the UI shows fresh state.
        if let Some(op) = self.engine.poll() {
            let auto_launch = self.store.settings.auto_launch;
            self.dash.on_op_done(op, auto_launch);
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
            // ProtoHax keeps the system bars transparent — the inset simply
            // continues the app background in both themes.
            let color = theme::scheme().background;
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
                    .fill(theme::scheme().background)
                    .inner_margin(egui::Margin {
                        left: gui_layout::CONTENT_MARGIN.0,
                        right: gui_layout::CONTENT_MARGIN.1,
                        top: gui_layout::CONTENT_MARGIN.2,
                        bottom: gui_layout::CONTENT_MARGIN.3,
                    }),
            )
            .show(ctx, |ui| self.central_ui(ui));

        self.connect_fab(ctx);
        self.modules_ui(ctx);

        if self.about_open {
            let mut open = self.about_open;
            let s = theme::scheme();
            egui::Window::new(CLIENT_NAME)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    // ProtoHax `DialogAbout`: app name, version, license line
                    // and a tappable source-code link.
                    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(env!("CARGO_PKG_VERSION"))
                                .color(s.on_surface_variant)
                                .size(14.0),
                        );
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("Licensed under MIT").color(s.on_surface_variant).size(14.0),
                        );
                        ui.add_space(6.0);
                        let link = ui.label(
                            egui::RichText::new("View our source code on GitHub")
                                .color(s.primary)
                                .size(14.0),
                        );
                        if link.clicked() {
                            let _ = crate::mc_detect::open_url("https://github.com/linkedtick/rnk");
                        }
                        if link.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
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
            || self.modules_open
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
