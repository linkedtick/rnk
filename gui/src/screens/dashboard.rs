//! Dashboard — the reference layout: client title (in the app bar),
//! Microsoft account card, Detected Application card, a large empty area,
//! and the floating Connect button sitting just above the bottom
//! navigation.

use super::Tab;
use crate::auth_ui::AuthUi;
use crate::engine::{EngineHandle, Op, OpDone};
use crate::state::Store;
use crate::theme;
use eframe::egui;
use relay_engine::engine::{EngineState, PingOutcome};

#[derive(Default)]
pub struct DashState {
    /// Explicit relay target (set by the Servers screen's Join action).
    pub load_host: String,
    pub load_port: String,
    pub load_local: String,
    /// A connect/disconnect operation is in flight.
    pub busy: bool,
    /// Last connection error, shown inline on the Dashboard.
    pub error: String,
}

impl DashState {
    pub fn load_target(&mut self, host: String, port: u16, local_port: u16) {
        self.load_host = host;
        self.load_port = port.to_string();
        self.load_local = local_port.to_string();
        self.error.clear();
    }

    pub fn on_op_done(&mut self, op: OpDone) {
        self.busy = false;
        match op {
            OpDone::Start(Ok(())) => self.error.clear(),
            OpDone::Start(Err(e)) => self.error = e,
            OpDone::Stop(Ok(())) => self.error.clear(),
            OpDone::Stop(Err(e)) => self.error = e,
            OpDone::Ping(Ok(PingOutcome { rtt_ms, motd, server_version })) => {
                let _ = (rtt_ms, motd, server_version);
            }
            OpDone::Ping(Err(_)) => {}
        }
    }

    /// The relay target: explicit Join target → last used → newest saved
    /// server. Never hardcoded.
    fn resolved_target(&self, store: &Store) -> Option<(String, u16, u16)> {
        let host = self.load_host.trim();
        if !host.is_empty() {
            let port: u16 = self.load_port.trim().parse().ok().filter(|p| *p > 0)?;
            let local: u16 = self.load_local.trim().parse().ok().filter(|p| *p > 0)?;
            return Some((host.to_string(), port, local));
        }
        let last = &store.settings;
        if !last.last_host.is_empty() && last.last_port > 0 {
            let local = if last.last_local > 0 { last.last_local } else { 19133 };
            return Some((last.last_host.clone(), last.last_port, local));
        }
        store
            .configs
            .last()
            .map(|c| (c.host.clone(), c.port, c.local_port))
    }

    /// The Connect workflow: authentication → Minecraft installed →
    /// supported version → server configured → start the real relay.
    pub fn try_connect(
        &mut self,
        engine: &EngineHandle,
        store: &mut Store,
        auth: &AuthUi,
        mc_version: Option<&str>,
    ) {
        if self.busy {
            return; // prevent repeated connection requests while connecting
        }
        if engine.status().state == EngineState::Running {
            self.submit_stop(engine);
            return;
        }
        self.error.clear();

        //1. Microsoft authentication.
        if auth.current().is_none() {
            self.error = "Sign in to a Microsoft account first.".into();
            return;
        }

        //2. Minecraft installed (dynamic PackageManager check).
        let installed = mc_version.map(str::trim).filter(|v| !v.is_empty());
        let Some(installed) = installed else {
            self.error = "Minecraft is not installed.".into();
            return;
        };

        //3. Installed version supported?
        let recommended = mc_auth::CLIENT_VERSION;
        if installed != recommended {
            self.error = format!(
                "Minecraft v{installed} is not supported (requires v{recommended})."
            );
            return;
        }

        //4. A server to join.
        let Some((host, port, local)) = self.resolved_target(store) else {
            self.error = "No server configured — add one from Servers (⋮ menu).".into();
            return;
        };

        //5. Start the actual relay connection workflow.
        self.busy = true;
        store.settings.last_host = host.clone();
        store.settings.last_port = port;
        store.settings.last_local = local;
        store.save_settings();
        relay_engine::log_info!(
            "gui",
            "connect: {host}:{port} (local :{local}) as {}",
            installed
        );
        if !engine.submit(Op::Start {
            host,
            port,
            local_port: local,
        }) {
            self.busy = false;
            self.error = "Engine busy — try again.".into();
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
            self.error = "Engine busy — try again.".into();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        engine: &EngineHandle,
        store: &mut Store,
        auth: &AuthUi,
        nav: &mut Tab,
        mc_version: Option<&str>,
    ) {
        let s = theme::scheme();
        ui.add_space(2.0);

        // --- Microsoft account card (warning / signed-in status) ---
        if auth.current().is_none() {
            let inner = theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                    let painter = ui.painter();
                    let c = rect.center();
                    let pts = vec![
                        egui::pos2(c.x, c.y - 15.0),
                        egui::pos2(c.x + 16.0, c.y + 13.0),
                        egui::pos2(c.x - 16.0, c.y + 13.0),
                    ];
                    painter.add(egui::epaint::PathShape {
                        points: pts.clone(),
                        closed: true,
                        fill: s.error,
                        stroke: egui::Stroke::NONE,
                    });
                    painter.text(
                        egui::pos2(c.x, c.y + 4.0),
                        egui::Align2::CENTER_CENTER,
                        "!",
                        egui::FontId::proportional(17.0),
                        s.background,
                    );
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Sign in to a Microsoft account")
                                .strong()
                                .size(16.5),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(
                                "You need to sign in with a Microsoft account to use the client.",
                            )
                            .size(13.5)
                            .color(s.on_surface_variant),
                        );
                    });
                });
            });
            let resp = ui.interact(
                inner.response.rect,
                ui.make_persistent_id("ms_account_card"),
                egui::Sense::click(),
            );
            if resp.clicked() {
                *nav = Tab::Accounts;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        } else {
            let acc = auth.current().expect("checked above").clone();
            let name = acc.gamertag.clone().unwrap_or_else(|| acc.remark.clone());
            let inner = theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
                    theme::check_circle_icon(ui.painter(), rect, s.primary);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Microsoft account").strong().size(16.5),
                        );
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Signed in as {name} — tap to manage accounts."
                            ))
                            .size(13.5)
                            .color(s.on_surface_variant),
                        );
                    });
                });
            });
            let resp = ui.interact(
                inner.response.rect,
                ui.make_persistent_id("ms_account_card"),
                egui::Sense::click(),
            );
            if resp.clicked() {
                *nav = Tab::Accounts;
            }
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }

        // --- Detected Application card ---
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                theme::grass_block_icon(ui.painter(), rect);
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Detected Application").strong().size(16.5),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Minecraft ({})",
                            crate::mc_detect::MINECRAFT_PACKAGE
                        ))
                        .strong()
                        .size(15.0),
                    );
                    ui.add_space(3.0);
                    match mc_version.map(str::trim).filter(|v| !v.is_empty()) {
                        Some(version) => {
                            ui.label(
                                egui::RichText::new(format!("Current Version: v{version}"))
                                    .size(13.5)
                                    .color(s.on_surface_variant),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Recommended Version: v{}",
                                    mc_auth::CLIENT_VERSION
                                ))
                                .size(13.5)
                                .color(s.on_surface_variant),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new("Minecraft is not installed")
                                    .size(13.5)
                                    .color(s.error),
                            );
                        }
                    }
                });
            });
        });

        // --- Inline connection status / error ---
        if !self.error.is_empty() {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new(self.error.clone())
                        .size(13.5)
                        .color(s.error)
                        .wrap(),
                );
            });
        }
        let status = engine.status();
        if status.state == EngineState::Running {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                let target = if status.server.is_empty() {
                    "the configured server".to_string()
                } else {
                    format!("{}:{}", status.server, status.server_port)
                };
                ui.label(
                    egui::RichText::new(format!("Relay running — forwarding to {target}"))
                        .size(13.5)
                        .color(s.primary),
                );
            });
        }

        // --- Floating Connect button ---
        // Positioned with pure math relative to the content panel (whose
        // bottom edge is the top of the bottom navigation bar), so it
        // always floats just above the navigation on every screen size.
        let running = status.state == EngineState::Running;
        let (text, fill, fg) = if self.busy {
            (
                if running { "Stopping…" } else { "Connecting…" },
                s.surface_container_high,
                s.primary,
            )
        } else if running {
            ("Disconnect", s.tertiary_container, s.on_tertiary_container)
        } else {
            ("Connect", s.primary_container, s.on_primary_container)
        };

        let panel = ui.max_rect();
        let galley = ui.ctx().fonts(|f| {
            f.layout_no_wrap(text.to_string(), egui::FontId::proportional(15.5), fg)
        });
        let fab_w = (20.0 + 24.0 + 10.0 + galley.size().x + 20.0).max(150.0);
        let fab_h = 52.0;
        let (fx, fy) = gui_layout::fab_top_left(panel.right(), panel.bottom(), fab_w, fab_h);

        egui::Area::new(egui::Id::new("fab"))
            .fixed_pos(egui::pos2(fx, fy))
            .show(ui.ctx(), |ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(fab_w, fab_h), egui::Sense::click());
                let painter = ui.painter();
                let bg = if resp.hovered() && !self.busy {
                    egui::Color32::from_rgb(
                        (fill.r() as u16 + 14).min(255) as u8,
                        (fill.g() as u16 + 14).min(255) as u8,
                        (fill.b() as u16 + 14).min(255) as u8,
                    )
                } else {
                    fill
                };
                painter.rect_filled(rect, 26.0, bg);

                let icon_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 20.0 + 12.0, rect.center().y),
                    egui::vec2(24.0, 24.0),
                );
                if self.busy {
                    let t = ui.input(|i| i.time) as f32;
                    theme::spinner(painter, icon_rect, fg, t * 6.0);
                } else {
                    theme::chain_icon(painter, icon_rect, fg);
                }
                painter.galley(
                    egui::pos2(
                        rect.left() + 20.0 + 24.0 + 10.0,
                        rect.center().y - galley.size().y / 2.0,
                    ),
                    galley,
                    fg,
                );

                if resp.clicked() && !self.busy {
                    if running {
                        self.submit_stop(engine);
                    } else {
                        self.try_connect(engine, store, auth, mc_version);
                    }
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            });
    }
}
