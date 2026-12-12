//! Servers — the server browser: automatic Bedrock LAN discovery, saved
//! (favorite) servers, manual entry, and joining (which drives the real
//! relay engine).

use super::Tab;
use super::dashboard::DashState;
use crate::engine::EngineHandle;
use crate::net_ui::NetUi;
use crate::state::Store;
use crate::auth_ui::AuthUi;
use crate::theme;
use eframe::egui;

#[derive(Default)]
pub struct ServersState {
    pub add_open: bool,
    form_name: String,
    form_host: String,
    form_port: String,
    form_local: String,
    form_error: Option<String>,
    /// Open row menu: (config id, screen position for the popup).
    menu: Option<(String, egui::Pos2)>,
    auto_scan_done: bool,
}

impl ServersState {
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        dash: &mut DashState,
        engine: &EngineHandle,
        net: &mut NetUi,
        auth: &AuthUi,
        nav: &mut Tab,
        mc_version: Option<&str>,
    ) {
        let s = theme::scheme();

        // First visit: kick off a real LAN scan automatically.
        if !self.auto_scan_done && !net.scanning && net.last_scan_ms == 0 {
            self.auto_scan_done = true;
            net.start_scan();
        }

        // --- LAN section ---
        self.section(ui, "LAN servers");
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if net.scanning {
                    ui.label(
                        egui::RichText::new("Scanning…")
                            .size(13.0)
                            .color(s.on_surface_variant),
                    );
                } else if theme::text_button(ui, "Scan").clicked() {
                    net.start_scan();
                }
            });
        });
        if net.scanning {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("Scanning the local network…")
                        .size(13.5)
                        .color(s.on_surface_variant),
                );
            });
        }
        if net.lan.is_empty() && !net.scanning {
            theme::card(ui, |ui| {
                ui.label(
                    egui::RichText::new("No LAN servers found")
                        .size(14.5)
                        .color(s.on_surface_variant),
                );
                ui.label(
                    egui::RichText::new(
                        "Open a world to LAN in Minecraft on the same network, then tap Scan.",
                    )
                    .size(13.0)
                    .color(s.outline),
                );
            });
        }
        for srv in net.lan.clone() {
            theme::card(ui, |ui| {
                let players = format!("{}/{}", srv.info.players, srv.info.max_players);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(srv.info.name.clone())
                            .strong()
                            .size(16.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(players)
                                .strong()
                                .size(14.0)
                                .color(s.primary),
                        );
                    });
                });
                let addr = srv
                    .advertised
                    .unwrap_or(srv.addr);
                let desc = format!(
                    "{} · {} · {}:{}",
                    srv.info.version,
                    srv.info.sub_motd,
                    addr.ip(),
                    addr.port()
                );
                ui.label(
                    egui::RichText::new(desc)
                        .size(13.0)
                        .color(s.on_surface_variant),
                );
                ui.add_space(6.0);
                if theme::tonal_button(ui, "Join").clicked() {
                    self.join(
                        dash,
                        engine,
                        store,
                        auth,
                        nav,
                        mc_version,
                        addr.ip().to_string(),
                        addr.port(),
                        19132,
                        &srv.info.name,
                    );
                }
            });
        }

        // --- Saved section ---
        self.section(ui, "Saved servers");
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::text_button(ui, "Add server").clicked() {
                    self.add_open = true;
                    self.form_name.clear();
                    self.form_host.clear();
                    self.form_port = "19132".into();
                    self.form_local = "19133".into();
                    self.form_error = None;
                }
            });
        });
        if store.configs.is_empty() {
            theme::card(ui, |ui| {
                ui.label(
                    egui::RichText::new("No saved servers yet")
                        .size(14.5)
                        .color(s.on_surface_variant),
                );
                ui.label(
                    egui::RichText::new(
                        "Use the Add server button above to enter an address manually.",
                    )
                    .size(13.0)
                    .color(s.outline),
                );
            });
        }
        for cfg in store.configs.clone() {
            let key = format!("{}:{}", cfg.host, cfg.port);
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(cfg.name.clone()).strong().size(16.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                        let painter = ui.painter();
                        let c = rect.center();
                        for dx in [-6.0f32, 0.0, 6.0] {
                            painter.circle_filled(
                                egui::pos2(c.x + dx, c.y),
                                2.0,
                                s.on_surface_variant,
                            );
                        }
                        if resp.clicked() {
                            self.menu = Some((cfg.id.clone(), rect.left_bottom() + egui::vec2(-40.0, 6.0)));
                        }
                        if resp.hovered() {
                            painter.rect_filled(rect, 13.0, s.on_surface.gamma_multiply(0.08));
                        }
                    });
                });
                ui.label(
                    egui::RichText::new(format!("{} · local :{}", key, cfg.local_port))
                        .size(13.0)
                        .color(s.on_surface_variant),
                );
                if let Some(ping) = net.pings.get(&key) {
                    ui.label(
                        egui::RichText::new(ping.text.clone())
                            .size(12.5)
                            .color(if ping.ok { s.primary } else { s.error }),
                    );
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if theme::tonal_button(ui, "Join").clicked() {
                        self.join(
                            dash,
                            engine,
                            store,
                            auth,
                            nav,
                            mc_version,
                            cfg.host.clone(),
                            cfg.port,
                            cfg.local_port,
                            &cfg.name,
                        );
                    }
                    if theme::text_button(ui, "Test").clicked() {
                        net.start_ping(key.clone(), cfg.host.clone(), cfg.port);
                        net.pings.insert(
                            key.clone(),
                            crate::net_ui::PingResult {
                                ok: false,
                                text: "pinging…".into(),
                            },
                        );
                    }
                });
            });
        }

        ui.add_space(14.0);

        // --- Row menu (modal) ---
        if self.menu.is_some() {
            let full = ui.max_rect();
            let resp = ui.allocate_rect(full, egui::Sense::click());
            if resp.clicked() {
                self.menu = None;
            }
        }
        if let Some((id, pos)) = &self.menu {
            let id = id.clone();
            let pos = *pos;
            egui::Area::new(egui::Id::new(format!("srv-menu-{id}")))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    egui::Frame::none()
                        .fill(s.surface_container_high)
                        .rounding(10.0)
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(180.0);
                            if theme::text_button(ui, "Load into dashboard").clicked() {
                                if let Some(cfg) = store.configs.iter().find(|c| c.id == id) {
                                    dash.load_target(
                                        cfg.host.clone(),
                                        cfg.port,
                                        cfg.local_port,
                                    );
                                }
                                self.menu = None;
                            }
                            if theme::text_button(ui, "Remove").clicked() {
                                store.remove_config(&id);
                                self.menu = None;
                            }
                        });
                });
        }

        // --- Manual add dialog ---
        if self.add_open {
            let mut close = false;
            let mut save = false;
            egui::Window::new("Add server")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ui.ctx(), |ui| {
                    let err = self.form_error.clone();
                    ui.label(
                        egui::RichText::new("Name").size(13.0).color(s.outline),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form_name)
                            .hint_text("My survival server")
                            .desired_width(280.0),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Address").size(13.0).color(s.outline),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.form_host)
                            .hint_text("play.example.net")
                            .desired_width(280.0),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Port").size(13.0).color(s.outline),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.form_port)
                                    .hint_text("19132")
                                    .desired_width(120.0),
                            );
                        });
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new("Local port")
                                    .size(13.0)
                                    .color(s.outline),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.form_local)
                                    .hint_text("19133")
                                    .desired_width(120.0),
                            );
                        });
                    });
                    if let Some(e) = &err {
                        ui.add_space(6.0);
                        ui.label(egui::RichText::new(e.clone()).size(13.0).color(s.error));
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if theme::text_button(ui, "Cancel").clicked() {
                            close = true;
                        }
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if theme::tonal_button(ui, "Add").clicked() {
                                    save = true;
                                }
                            },
                        );
                    });
                });
            if save {
                let name = self.form_name.trim().to_string();
                let host = self.form_host.trim().to_string();
                let port: u16 = self.form_port.trim().parse().unwrap_or(0);
                let local: u16 = self.form_local.trim().parse().unwrap_or(0);
                if name.is_empty() {
                    self.form_error = Some("name is required".into());
                } else if host.is_empty() {
                    self.form_error = Some("address is required".into());
                } else if port == 0 {
                    self.form_error = Some("port must be a number between 1 and 65535".into());
                } else if local == 0 {
                    self.form_error = Some("local port must be a number between 1 and 65535".into());
                } else {
                    store.add_config(&name, &host, port, local);
                    self.add_open = false;
                }
            } else if close {
                self.add_open = false;
            }
        }
    }

    fn section(&self, ui: &mut egui::Ui, title: &str) {
        let s = theme::scheme();
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(14.0)
                    .color(s.on_surface_variant),
            );
        });
        ui.add_space(4.0);
    }

    /// Points the relay at a server and runs the full Connect workflow
    /// (auth + Minecraft + version checks), then returns to the Dashboard.
    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        dash: &mut DashState,
        engine: &EngineHandle,
        store: &mut Store,
        auth: &AuthUi,
        nav: &mut Tab,
        mc_version: Option<&str>,
        host: String,
        port: u16,
        local_port: u16,
        label: &str,
    ) {
        relay_engine::log_info!("servers", "join requested: {label} ({host}:{port})");
        dash.load_target(host, port, local_port);
        dash.try_connect(engine, store, auth, mc_version);
        *nav = Tab::Dashboard;
    }
}
