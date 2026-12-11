//! Dashboard — the ProtoHax-style home screen: login alert, current
//! account, the connection card, quick targets, and the extended FAB
//! (Start/Stop relay).

use super::Tab;
use crate::auth_ui::AuthUi;
use crate::engine::{EngineHandle, Op, OpDone};
use crate::state::Store;
use crate::theme;
use eframe::egui;
use relay_engine::engine::{EngineState, PingOutcome};

#[derive(Default)]
pub struct DashState {
    pub load_host: String,
    pub load_port: String,
    pub load_local: String,
    pub ping_out: Option<String>,
    pub busy: bool,
    pub error: String,
}

impl DashState {
    pub fn load_target(&mut self, host: String, port: u16, local_port: u16) {
        self.load_host = host;
        self.load_port = port.to_string();
        self.load_local = local_port.to_string();
        self.ping_out = None;
        self.error.clear();
    }

    pub fn on_op_done(&mut self, op: OpDone) {
        self.busy = false;
        match op {
            OpDone::Start(Ok(())) => self.error.clear(),
            OpDone::Start(Err(e)) => self.error = e,
            OpDone::Stop(Ok(())) => {
                self.error.clear();
                self.ping_out = None;
            }
            OpDone::Stop(Err(e)) => self.error = e,
            OpDone::Ping(Ok(PingOutcome {
                rtt_ms,
                motd,
                server_version,
            })) => {
                self.ping_out = Some(format!("{rtt_ms} ms — {server_version} — {motd}"));
            }
            OpDone::Ping(Err(e)) => self.ping_out = Some(format!("ping failed: {e}")),
        }
    }

    fn submit_start(&mut self, engine: &EngineHandle) {
        let port: u16 = match self.load_port.trim().parse() {
            Ok(p) if p > 0 => p,
            _ => {
                self.error = "upstream port must be a number between 1 and 65535".into();
                return;
            }
        };
        let local: u16 = match self.load_local.trim().parse() {
            Ok(p) if p > 0 => p,
            _ => {
                self.error = "local port must be a number between 1 and 65535".into();
                return;
            }
        };
        let host = self.load_host.trim().to_string();
        if host.is_empty() {
            self.error = "server address is required".into();
            return;
        }
        if self.busy {
            return;
        }
        self.busy = true;
        self.error.clear();
        relay_engine::log_info!(
            "gui",
            "starting relay to {host}:{port} (local :{local})"
        );
        if !engine.submit(Op::Start {
            host: host.clone(),
            port,
            local_port: local,
        }) {
            self.busy = false;
            self.error = "engine busy — try again".into();
        }
    }

    fn submit_stop(&mut self, engine: &EngineHandle) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error.clear();
        if !engine.submit(Op::Stop) {
            self.busy = false;
            self.error = "engine busy — try again".into();
        }
    }
}

impl DashState {
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut eframe::egui::Ui,
        engine: &EngineHandle,
        store: &Store,
        auth: &AuthUi,
        nav: &mut Tab,
    ) {
        let s = theme::scheme();
        ui.add_space(4.0);

        // --- Login alert (ProtoHax LoginAlert → Accounts) ---
        if auth.current().is_none() {
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    // Warning triangle glyph.
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    let painter = ui.painter();
                    let c = rect.center();
                    let pts = vec![
                        egui::pos2(c.x, c.y - 9.0),
                        egui::pos2(c.x + 9.5, c.y + 8.0),
                        egui::pos2(c.x - 9.5, c.y + 8.0),
                    ];
                    painter.add(egui::epaint::PathShape {
                        points: pts,
                        closed: true,
                        fill: s.error_container,
                        stroke: egui::Stroke::new(1.8, s.error).into(),
                    });
                    painter.text(
                        egui::pos2(c.x, c.y - 3.0),
                        egui::Align2::CENTER_CENTER,
                        "!",
                        egui::FontId::proportional(13.0),
                        s.error,
                    );
                    ui.label(
                        egui::RichText::new("Sign in required").strong().size(16.0),
                    );
                });
                ui.label(
                    egui::RichText::new(
                        "No Microsoft account is selected. Add one to authenticate with servers.",
                    )
                    .size(13.5)
                    .color(s.on_surface_variant),
                );
                ui.add_space(6.0);
                if theme::text_button(ui, "Add account").clicked() {
                    *nav = Tab::Accounts;
                }
            });
        } else if let Some(acc) = auth.current() {
            // --- Current account card (ProtoHax: name + Selected badge) ---
            let acc = acc.clone();
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&acc.remark).strong().size(16.0));
                    if acc.selected {
                        ui.label(
                            egui::RichText::new("Selected").strong().size(13.0).color(s.primary),
                        );
                    }
                });
                let desc = match &acc.gamertag {
                    Some(name) => format!("{} · profile {}", name, short(&acc.id)),
                    None => format!("profile {}", short(&acc.id)),
                };
                ui.label(
                    egui::RichText::new(desc)
                        .size(13.0)
                        .color(s.on_surface_variant),
                );
                ui.add_space(6.0);
                if theme::text_button(ui, "Manage account").clicked() {
                    *nav = Tab::Accounts;
                }
            });
        }

        // --- Connection card ---
        theme::card(ui, |ui| {
            let status = engine.status();
            let running = status.state == EngineState::Running;
            ui.horizontal(|ui| {
                let (label, color) = if !self.error.is_empty() && !running {
                    ("Error", s.error)
                } else if running {
                    ("Connected", s.primary)
                } else if self.busy {
                    ("Working…", s.primary)
                } else {
                    ("Disconnected", s.on_surface_variant)
                };
                // Status pill.
                let pill = egui::Frame::none()
                    .fill(if running {
                        s.primary_container
                    } else {
                        s.surface_container_high
                    })
                    .rounding(14.0)
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) =
                                ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, color);
                            ui.label(
                                egui::RichText::new(label)
                                    .strong()
                                    .size(14.0)
                                    .color(if running { s.on_primary_container } else { color }),
                            );
                        });
                    });
                let _ = pill;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("MC 1.26.66 · protocol 2225")
                            .size(12.0)
                            .color(s.outline),
                    );
                });
            });

            if !self.error.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(&self.error)
                        .size(13.0)
                        .color(s.error),
                );
            }

            ui.add_space(8.0);

            // Details grid.
            egui::Grid::new("conn_grid")
                .num_columns(2)
                .spacing([16.0, 3.0])
                .show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, k: &str, v: String| {
                        ui.label(
                            egui::RichText::new(k).size(13.5).color(s.on_surface_variant),
                        );
                        ui.label(egui::RichText::new(v).size(13.5).monospace());
                        ui.end_row();
                    };
                    row(ui, "Server", status.server.clone());
                    row(
                        ui,
                        "Upstream",
                        if status.server_port > 0 {
                            format!(":{}", status.server_port)
                        } else {
                            "—".into()
                        },
                    );
                    row(ui, "Peers", status.peers.to_string());
                    row(
                        ui,
                        "Packets",
                        format!("{} in / {} out", status.packets_in, status.packets_out),
                    );
                    row(
                        ui,
                        "Bytes",
                        format!(
                            "{} in / {} out",
                            crate::screens::bytes(status.bytes_in),
                            crate::screens::bytes(status.bytes_out)
                        ),
                    );
                    row(ui, "Uptime", crate::screens::uptime(status.uptime_ms));
                });

            ui.add_space(8.0);

            // Inputs — stacked to stay readable on narrow screens.
            ui.label(
                egui::RichText::new("Server address").size(12.5).color(s.outline),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.load_host)
                    .hint_text("play.example.net")
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Port").size(12.5).color(s.outline));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.load_port)
                            .hint_text("19132")
                            .desired_width(ui.available_width() * 0.45),
                    );
                });
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Local port").size(12.5).color(s.outline));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.load_local)
                            .hint_text("19133")
                            .desired_width(ui.available_width()),
                    );
                });
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if theme::text_button(ui, "Ping server").clicked() && !self.busy {
                    let host = self.load_host.trim().to_string();
                    let port: u16 = self.load_port.trim().parse().unwrap_or(19132);
                    if !host.is_empty() {
                        self.busy = true;
                        self.ping_out = Some("pinging…".into());
                        if !engine.submit(Op::Ping {
                            host: host.clone(),
                            port,
                        }) {
                            self.busy = false;
                            self.ping_out = Some("engine busy".into());
                        }
                    }
                }
                if let Some(out) = &self.ping_out {
                    ui.label(egui::RichText::new(out).size(12.5).weak());
                }
            });
        });

        // --- Quick targets ---
        if !store.configs.is_empty() {
            theme::card(ui, |ui| {
                ui.label(
                    egui::RichText::new("Quick targets")
                        .strong()
                        .size(13.5)
                        .color(s.on_surface_variant),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for cfg in &store.configs {
                        if theme::tonal_button(ui, &cfg.name).clicked() {
                            self.load_target(cfg.host.clone(), cfg.port, cfg.local_port);
                        }
                    }
                });
            });
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(
                egui::RichText::new(
                    "Relay only forwards traffic between your device and the server you choose.",
                )
                .size(12.0)
                .color(s.outline),
            );
        });

        // --- Extended FAB (Start / Stop) ---
        let status = engine.status();
        let running = status.state == EngineState::Running;
        let label = if running { "Stop relay" } else { "Start relay" };
        let fill = if running {
            s.tertiary_container
        } else {
            s.primary_container
        };
        let fg = if running {
            s.on_tertiary_container
        } else {
            s.on_primary_container
        };
        egui::Area::new(egui::Id::new("fab"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
            .show(ui.ctx(), |ui| {
                let galley = ui.ctx().fonts(|f| {
                    f.layout_no_wrap(
                        label.to_string(),
                        egui::FontId::proportional(15.0),
                        fg,
                    )
                });
                let w = 16.0 + 22.0 + 10.0 + galley.size().x + 18.0;
                let size = egui::vec2(w.max(140.0), 50.0);
                let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                let painter = ui.painter();
                let bg = if resp.hovered() {
                    egui::Color32::from_rgb(
                        (fill.r() as u16 + 14).min(255) as u8,
                        (fill.g() as u16 + 14).min(255) as u8,
                        (fill.b() as u16 + 14).min(255) as u8,
                    )
                } else {
                    fill
                };
                painter.rect_filled(rect, 16.0, bg);
                // Icon: play triangle or stop square.
                let icon_c = egui::pos2(rect.left() + 16.0 + 11.0, rect.center().y);
                if running {
                    painter.rect_filled(
                        egui::Rect::from_center_size(icon_c, egui::vec2(16.0, 16.0)),
                        2.0,
                        fg,
                    );
                } else {
                    painter.add(egui::epaint::PathShape {
                        points: vec![
                            egui::pos2(icon_c.x - 6.0, icon_c.y - 9.0),
                            egui::pos2(icon_c.x + 9.0, icon_c.y),
                            egui::pos2(icon_c.x - 6.0, icon_c.y + 9.0),
                        ],
                        closed: true,
                        fill: fg,
                        stroke: egui::Stroke::NONE.into(),
                    });
                }
                painter.galley(
                    egui::pos2(rect.left() + 16.0 + 22.0 + 10.0, rect.center().y - galley.size().y / 2.0),
                    galley,
                    fg,
                );
                if resp.clicked() {
                    if running {
                        self.submit_stop(engine);
                    } else {
                        self.submit_start(engine);
                    }
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            });
    }
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}
