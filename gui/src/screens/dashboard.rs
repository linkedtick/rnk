//! Dashboard content — the nibiru reference cards: Microsoft account
//! sign-in alert (only when signed out) and the Selected Application card with the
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

    pub fn on_op_done(&mut self, op: OpDone, auto_launch: bool) {
        self.busy = false;
        match op {
            OpDone::Start(Ok(())) => {
                self.error.clear();
                self.error_dialog = None;
                // The relay and its LAN entry are live — bring Minecraft up
                // so the game is ready on the Friends → LAN Games list.
                // Gated by the "Auto-launch Minecraft" module toggle.
                if auto_launch {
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
                                     screen — the LAN entry appears under Friends > LAN Games."
                                ),
                            ));
                        }
                    }
                } else {
                    relay_engine::log_info!(
                        "gui",
                        "auto-launch module off — open Minecraft manually"
                    );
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
            multicast_lock: store.settings.multicast_lock,
            wake_lock: store.settings.wake_lock,
            lan_advertise: store.settings.lan_advertise,
            ping_log: store.settings.ping_log,
            mc_version: store.settings.target_version.clone(),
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
    /// the Selected Application card, then inline status messages.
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

        // --- Sign-in alert (ProtoHax: shown only while no account is
        // selected — the signed-in state lives on the Accounts screen) ---
        if auth.current().is_none() {
            let inner = theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) =
                        ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                    theme::warning_icon(ui.painter(), icon_rect, s.error);
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(
                            "Sign in a Microsoft account to connect Xbox authenticated servers",
                        )
                        .font(egui::FontId::proportional(14.5))
                        .color(s.on_surface),
                    );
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
                let overlay = ui.painter_at(inner.response.rect);
                overlay.rect_filled(
                    inner.response.rect,
                    17.0,
                    theme::palette::TEXT.gamma_multiply(0.035),
                );
            }
        }

        // --- Selected Application card (ProtoHax geometry: header line,
        // round icon + bold name, then Current / Recommended versions) ---
        theme::card(ui, |ui| {
            let installed = mc_version.map(str::trim).filter(|v| !v.is_empty());
            ui.label(
                egui::RichText::new(if installed.is_some() {
                    "Selected Application"
                } else {
                    "Select an Application"
                })
                .font(egui::FontId::proportional(15.5))
                .color(s.on_surface),
            );
            ui.add_space(8.0);
            match installed {
                Some(version) => {
                    ui.horizontal(|ui| {
                        if let Some(texture) = texture {
                            ui.add(egui::Image::new((texture.id(), egui::vec2(20.0, 20.0))));
                        } else {
                            let (icon_rect, _) =
                                ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::hover());
                            theme::grass_block_icon(ui.painter(), icon_rect);
                        }
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Minecraft ({})",
                                crate::mc_detect::MINECRAFT_PACKAGE
                            ))
                            .font(egui::FontId::proportional(14.0))
                            .strong()
                            .color(s.on_surface),
                        );
                    });
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("Current: v{version}"))
                            .font(egui::FontId::proportional(14.0))
                            .color(s.on_surface),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Recommended: v{}",
                            mc_auth::CLIENT_VERSION
                        ))
                        .font(egui::FontId::proportional(14.0))
                        .color(s.on_surface),
                    );
                }
                None => {
                    ui.label(
                        egui::RichText::new("No application selected")
                            .font(egui::FontId::proportional(14.0))
                            .color(s.on_surface_variant),
                    );
                }
            }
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
                    "Relay running · {target}\nIn Minecraft: Friends > LAN Games > {}",
                    relay_engine::protocol::RELAY_MOTD_NAME
                ))
                .size(13.0)
                .color(s.primary),
            );

            // LAN readiness — everything that previously only existed in
            // the Logs ring, surfaced where the user actually looks.
            ui.add_space(4.0);
            // The answered-ping counter is ALWAYS visible while running —
            // it is the decisive diagnostic for "Minecraft shows no LAN
            // server": >0 = pings arrive,0 = nothing is received.
            let advertise_on = store.settings.lan_advertise;
            if advertise_on {
                ui.label(
                    egui::RichText::new(format!(
                        "LAN advertisement active on :19132 — {} ping(s) answered",
                        status.lan_pings_rx
                    ))
                    .size(13.0)
                    .color(s.on_surface_variant),
                );
            } else {
                ui.label(
                    egui::RichText::new(
                        "LAN advertisement module is off — Minecraft will not see this relay",
                    )
                    .size(13.0)
                    .color(theme::palette::WARNING),
                );
            }
            // Loopback self-test result: multicast + broadcast, as Minecraft
            // would send them. Both ok = packets CAN arrive on this device
            // (then the counter above says whether MC's query did); FAILED
            // = the local path (interface/lock) is the problem.
            if store.settings.lan_advertise {
                match status.lan_self_test {
                    None => {
                        ui.label(
                            egui::RichText::new("LAN self-test running…")
                                .size(13.0)
                                .color(s.on_surface_variant),
                        );
                    }
                    Some((multicast, broadcast)) => {
                        let line = format!(
                            "LAN self-test: multicast {}, broadcast {}",
                            if multicast { "ok" } else { "FAILED" },
                            if broadcast { "ok" } else { "FAILED" },
                        );
                        ui.label(
                            egui::RichText::new(line)
                                .size(13.0)
                                .color(if multicast && broadcast {
                                    s.on_surface_variant
                                } else {
                                    theme::palette::WARNING
                                }),
                        );
                    }
                }
            }
            // NetherNet discovery (UDP 7551) — what current Minecraft
            // actually queries for the Friends → LAN list. The count only
            // moves once the LAN Games tab is open and the client asks.
            if store.settings.lan_advertise {
                ui.label(
                    egui::RichText::new(format!(
                        "NetherNet discovery (UDP 7551): {} request(s) answered",
                        status.nether_requests
                    ))
                    .size(13.0)
                    .color(s.on_surface_variant),
                );
            }
            let mut problems: Vec<String> = Vec::new();
            if !status.lan_port_bound {
                problems.push("advertisement socket not bound".into());
            }
            if !status.lan_multicast_joined {
                problems.push("multicast group not joined".into());
            }
            if !store.settings.multicast_lock {
                problems.push("Wi-Fi multicast lock module is off".into());
            } else if !crate::mc_detect::multicast_lock_held()
                && status.lan_self_test != Some((true, true))
            {
                // The lock only gates over-the-air multicast reception; the
                // post-start self-test proves same-device loopback works, so
                // a missing lock API is not a discovery failure then.
                problems.push(format!(
                    "Wi-Fi multicast lock unavailable ({})",
                    crate::mc_detect::multicast_lock_error()
                        .unwrap_or_else(|| "not acquired".into())
                ));
            }
            if !problems.is_empty() {
                ui.label(
                    egui::RichText::new(format!("LAN discovery may fail: {}", problems.join(", ")))
                        .size(13.0)
                        .color(theme::palette::WARNING),
                );
            }
        }
    }
}
