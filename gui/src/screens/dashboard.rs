//! Dashboard content — the nibiru reference cards: Microsoft account
//! warning (or signed-in status) and the Detected Application card with the
//! dynamically detected Minecraft version, plus inline connection status.
//! The Connect action lives in the shell's floating FAB.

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
    /// A modal dialog (title, body) — a Connect button that silently
    /// does nothing was the reported bug; launch failures surface here.
    pub error_dialog: Option<(String, String)>,
}

impl DashState {
    /// Record a connection failure: inline status + blocking dialog.
    fn fail(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.error = msg.clone();
        self.error_dialog = Some(("Can't connect".into(), msg));
    }

    pub fn load_target(&mut self, host: String, port: u16, local_port: u16) {
        self.load_host = host;
        self.load_port = port.to_string();
        self.load_local = local_port.to_string();
        self.error.clear();
    }

    pub fn on_op_done(&mut self, op: OpDone) {
        self.busy = false;
        match op {
            OpDone::Start(Ok(())) => {
                self.error.clear();
                self.error_dialog = None;
                // The relay and its LAN entry are live — bring Minecraft up
                // so the game is ready on the Friends → LAN Games list.
                match crate::mc_detect::launch_minecraft() {
                    Ok(()) => relay_engine::log_info!("gui", "Minecraft launched"),
                    Err(e) => {
                        relay_engine::log_warn!("gui", "could not launch Minecraft: {e}");
                        // The relay IS running — say so instead of only
                        // logging (the report was "Connect did nothing").
                        self.error_dialog = Some((
                            "Relay is running".into(),
                            format!(
                                "The relay started, but Minecraft couldn't be opened \
                                 automatically:\n{e}\n\nOpen Minecraft from your home \
                                 screen — the LAN entry appears under Friends → LAN Games."
                            ),
                        ));
                    }
                }
            }
            OpDone::Start(Err(e)) => self.fail(e),
            OpDone::Stop(Ok(())) => self.error.clear(),
            OpDone::Stop(Err(e)) => self.fail(e),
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
            self.fail("Sign in to a Microsoft account first — Accounts tab.");
            return;
        }

        //2. Minecraft installed (dynamic PackageManager check).
        let installed = mc_version.map(str::trim).filter(|v| !v.is_empty());
        let Some(installed) = installed else {
            self.fail("Minecraft is not installed.");
            return;
        };

        //3. Version note — the relay is a pure UDP forwarder and works
        // with whatever version is installed; never refuse to connect.
        let recommended = mc_auth::CLIENT_VERSION;
        if installed != recommended {
            relay_engine::log_warn!(
                "gui",
                "Minecraft v{installed} differs from the recommended v{recommended}; forwarding anyway"
            );
        }

        //4. A server to join.
        let Some((host, port, local)) = self.resolved_target(store) else {
            self.fail("No server configured yet — open Configs and add one.");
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
            self.fail("Engine busy — try again.");
        }
    }

    pub fn submit_stop(&mut self, engine: &EngineHandle) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error.clear();
        if !engine.submit(Op::Stop) {
            self.busy = false;
            self.fail("Engine busy — try again.");
        }
    }

    /// The Dashboard cards (nibiru geometry): Microsoft account card, then
    /// the Detected Application card, then inline status messages.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        engine: &EngineHandle,
        store: &mut Store,
        auth: &AuthUi,
        nav: &mut Tab,
        mc_version: Option<&str>,
        texture: Option<&egui::TextureHandle>,
    ) {
        let s = theme::scheme();

        // --- Microsoft account card (warning / signed-in status) ---
        let signed_in = auth.current().is_some();
        let inner = theme::card(ui, |ui| {
            ui.set_min_height(50.0);
            ui.horizontal_centered(|ui| {
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::vec2(42.0, 42.0), egui::Sense::hover());
                if signed_in {
                    theme::check_circle_icon(ui.painter(), icon_rect.shrink(2.0), s.primary);
                } else {
                    theme::warning_icon(ui.painter(), icon_rect.shrink(2.0), s.error);
                }
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    if signed_in {
                        let acc = auth.current().expect("checked above").clone();
                        let name =
                            acc.gamertag.clone().unwrap_or_else(|| acc.remark.clone());
                        ui.label(
                            egui::RichText::new("Microsoft account")
                                .font(egui::FontId::proportional(16.0))
                                .strong()
                                .color(s.on_surface),
                        );
                        ui.add_space(5.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Signed in as {name}\nTap to manage your Microsoft account."
                            ))
                            .font(egui::FontId::proportional(14.5))
                            .color(s.on_surface_variant),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Sign in to a Microsoft account")
                                .font(egui::FontId::proportional(16.0))
                                .strong()
                                .color(s.on_surface),
                        );
                        ui.add_space(5.0);
                        ui.label(
                            egui::RichText::new(
                                "You need to sign in with a Microsoft account\nto use the client.",
                            )
                            .font(egui::FontId::proportional(14.5))
                            .color(s.on_surface_variant),
                        );
                    }
                });
            });
        });
        // Whole-card click → Accounts page (nibiru warning card is tappable
        // in the reference).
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
            // Subtle elevation tint while the tappable card is hovered.
            let overlay = ui.painter_at(inner.response.rect);
            overlay.rect_filled(
                inner.response.rect,
                17.0,
                theme::palette::TEXT.gamma_multiply(0.035),
            );
        }

        // --- Detected Application card (nibiru geometry) ---
        ui.add_space(4.0); // card()'s own10 +4 =14 between cards
        theme::card(ui, |ui| {
            ui.set_min_height(70.0);
            ui.horizontal_centered(|ui| {
                if let Some(texture) = texture {
                    ui.add(egui::Image::new((
                        texture.id(),
                        egui::vec2(42.0, 50.0),
                    )));
                } else {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(48.0, 54.0), egui::Sense::hover());
                    theme::grass_block_icon(ui.painter(), icon_rect);
                }
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new("Detected Application")
                            .font(egui::FontId::proportional(16.0))
                            .strong()
                            .color(s.on_surface),
                    );
                    ui.add_space(3.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Minecraft ({})",
                            crate::mc_detect::MINECRAFT_PACKAGE
                        ))
                        .font(egui::FontId::proportional(15.0))
                        .strong()
                        .color(s.on_surface),
                    );
                    ui.add_space(5.0);
                    match mc_version.map(str::trim).filter(|v| !v.is_empty()) {
                        Some(version) => {
                            ui.label(
                                egui::RichText::new(format!("Current Version: v{version}"))
                                    .font(egui::FontId::proportional(14.0))
                                    .color(s.on_surface_variant),
                            );
                            ui.label(
                                egui::RichText::new(format!(
                                    "Recommended Version: v{}",
                                    mc_auth::CLIENT_VERSION
                                ))
                                .font(egui::FontId::proportional(14.0))
                                .color(s.on_surface_variant),
                            );
                        }
                        None => {
                            ui.label(
                                egui::RichText::new("Minecraft is not installed")
                                    .font(egui::FontId::proportional(14.0))
                                    .color(s.error),
                            );
                        }
                    }
                });
            });
        });

        // --- Inline connection status / error (nibiru message slot) ---
        if !self.error.is_empty() {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(self.error.clone())
                    .size(13.0)
                    .color(s.error),
            );
        }
        let status = engine.status();
        if status.state == EngineState::Running {
            ui.add_space(6.0);
            let target = if status.server.is_empty() {
                "the configured server".to_string()
            } else {
                format!("{}:{}", status.server, status.server_port)
            };
            ui.label(
                egui::RichText::new(format!(
                    "Relay running → {target}\nIn Minecraft: Friends → LAN Games → {}",
                    relay_engine::protocol::RELAY_MOTD_NAME
                ))
                .size(13.0)
                .color(s.primary),
            );

            // LAN readiness — everything that previously only existed in
            // the Logs ring, surfaced where the user actually looks.
            let mut problems: Vec<&str> = Vec::new();
            if !status.lan_port_bound {
                problems.push("advertisement not running on :19132");
            }
            if !status.lan_multicast_joined {
                problems.push("multicast group not joined");
            }
            if !crate::mc_detect::multicast_lock_held() {
                problems.push("Wi-Fi multicast lock unavailable");
            }
            ui.add_space(4.0);
            if problems.is_empty() {
                ui.label(
                    egui::RichText::new("LAN advertisement active on :19132 — ready for Friends → LAN Games")
                        .size(13.0)
                        .color(s.on_surface_variant),
                );
            } else {
                ui.label(
                    egui::RichText::new(format!("LAN discovery may fail: {}", problems.join(", ")))
                        .size(13.0)
                        .color(theme::palette::WARNING),
                );
            }
        }
    }
}
