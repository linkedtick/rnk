//! Dashboard: honest connection card backed by live engine state.

use super::uptime;
use crate::engine::{EngineHandle, Op, OpDone};
use relay_engine::engine::EngineState;

pub struct DashState {
    pub host: String,
    pub port: String,
    pub local_port: String,
    busy: Option<&'static str>,
    pub last_error: Option<String>,
    ping_result: Option<String>,
}

impl Default for DashState {
    fn default() -> Self {
        DashState {
            host: String::new(),
            port: "19132".to_string(),
            local_port: "19132".to_string(),
            busy: None,
            last_error: None,
            ping_result: None,
        }
    }
}

impl DashState {
    pub fn load_target(&mut self, host: &str, port: u16, local_port: u16) {
        self.host = host.to_string();
        self.port = port.to_string();
        self.local_port = local_port.to_string();
        self.ping_result = None;
        self.last_error = None;
    }

    /// Applies a completed engine operation.
    pub fn on_op_done(&mut self, done: OpDone) {
        self.busy = None;
        match done {
            OpDone::Start(Ok(())) => {
                self.last_error = None;
            }
            OpDone::Start(Err(err)) | OpDone::Stop(Err(err)) => {
                self.last_error = Some(err);
            }
            OpDone::Stop(Ok(())) => {
                self.last_error = None;
            }
            OpDone::Ping(Ok(outcome)) => {
                self.ping_result = Some(format!(
                    "{} ms — {} ({})",
                    outcome.rtt_ms, outcome.server_version, outcome.motd
                ));
            }
            OpDone::Ping(Err(err)) => {
                self.ping_result = Some(format!("no reply: {err}"));
            }
        }
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        engine: &EngineHandle,
        configs: &[crate::state::RelayConfig],
    ) {
        let snapshot = engine.status();

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("Bedrock Relay Client")
                .strong()
                .size(22.0),
        );
        ui.label(
            egui::RichText::new("Minecraft 1.26.66  ·  Protocol 2225  ·  local relay")
                .weak()
                .size(13.0),
        );
        ui.add_space(10.0);

        // ---- connection card ------------------------------------------------
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            ui.horizontal(|ui| {
                let (color, text) = match snapshot.state {
                    EngineState::Idle => (egui::Color32::from_gray(140), "IDLE"),
                    EngineState::Starting => (egui::Color32::from_rgb(255, 196, 0), "STARTING"),
                    EngineState::Running => (egui::Color32::from_rgb(64, 200, 120), "RUNNING"),
                    EngineState::Stopping => (egui::Color32::from_rgb(255, 196, 0), "STOPPING"),
                    EngineState::Error => (egui::Color32::from_rgb(255, 92, 92), "ERROR"),
                };
                egui::Frame::none()
                    .fill(color.linear_multiply(0.18))
                    .rounding(8.0)
                    .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                    .show(ui, |ui| {
                        ui.colored_label(color, egui::RichText::new(text).strong().size(13.0));
                    });
                if snapshot.state == EngineState::Running {
                    ui.label(
                        egui::RichText::new(format!(
                            "listening on 127.0.0.1:{}",
                            snapshot.local_port
                        ))
                        .weak(),
                    );
                }
            });

            ui.add_space(8.0);

            egui::Grid::new("conn_grid").num_columns(2).show(ui, |ui| {
                ui.label("Server");
                ui.label(
                    egui::RichText::new(format!(
                        "{}:{}",
                        if snapshot.server.is_empty() {
                            "—"
                        } else {
                            snapshot.server.as_str()
                        },
                        snapshot.server_port
                    ))
                    .monospace(),
                );
                ui.end_row();
                ui.label("Upstream target");
                let target = if self.host.trim().is_empty() {
                    "—".to_string()
                } else {
                    format!("{}:{}", self.host.trim(), self.port)
                };
                ui.label(egui::RichText::new(target).monospace());
                ui.end_row();
                ui.label("Peers");
                ui.label(snapshot.peers.to_string());
                ui.end_row();
                ui.label("Packets in / out");
                ui.label(format!("{} / {}", snapshot.packets_in, snapshot.packets_out));
                ui.end_row();
                ui.label("Bytes in / out");
                ui.label(format!("{} / {}", snapshot.bytes_in, snapshot.bytes_out));
                ui.end_row();
                if snapshot.state == EngineState::Running {
                    ui.label("Uptime");
                    ui.label(uptime(snapshot.uptime_ms));
                    ui.end_row();
                }
            });

            if let Some(err) = snapshot.error.as_deref().or(self.last_error.as_deref()) {
                ui.add_space(4.0);
                ui.colored_label(
                    egui::Color32::from_rgb(255, 92, 92),
                    egui::RichText::new(err).size(13.0),
                );
            }

            ui.add_space(10.0);

            // ---- target inputs ---------------------------------------------
            ui.horizontal(|ui| {
                ui.label("Host");
                ui.add(
                    egui::TextEdit::singleline(&mut self.host)
                        .hint_text("play.example.com")
                        .desired_width(170.0),
                );
                ui.label("Port");
                ui.add(
                    egui::TextEdit::singleline(&mut self.port)
                        .desired_width(64.0),
                );
                ui.label("Local");
                ui.add(
                    egui::TextEdit::singleline(&mut self.local_port)
                        .desired_width(64.0),
                );
            });

            ui.add_space(8.0);

            // ---- actions ----------------------------------------------------
            ui.horizontal(|ui| {
                let running = matches!(
                    snapshot.state,
                    EngineState::Running | EngineState::Starting | EngineState::Stopping
                );
                let busy = self.busy.is_some() || engine.busy();

                let start = ui.add_enabled(
                    !busy && !running && !self.host.trim().is_empty(),
                    egui::Button::new("Start relay"),
                );
                let stop = ui.add_enabled(
                    !busy && matches!(snapshot.state, EngineState::Running | EngineState::Starting),
                    egui::Button::new("Stop"),
                );
                let ping = ui.add_enabled(
                    !busy && !self.host.trim().is_empty(),
                    egui::Button::new("Ping server"),
                );

                if start.clicked() {
                    match (
                        self.port.trim().parse::<u16>(),
                        self.local_port.trim().parse::<u16>(),
                    ) {
                        (Ok(port), Ok(local_port)) => {
                            self.last_error = None;
                            self.ping_result = None;
                            let host = self.host.trim().to_string();
                            if engine.submit(Op::Start { host, port, local_port }) {
                                self.busy = Some("starting");
                            }
                        }
                        _ => {
                            self.last_error = Some("port must be a number between 1 and 65535".into());
                        }
                    }
                }
                if stop.clicked() && engine.submit(Op::Stop) {
                    self.busy = Some("stopping");
                }
                if ping.clicked() {
                    let host = self.host.trim().to_string();
                    if let Ok(port) = self.port.trim().parse::<u16>() {
                        if engine.submit(Op::Ping { host, port }) {
                            self.busy = Some("pinging");
                            self.ping_result = None;
                        }
                    } else {
                        self.ping_result = Some("port must be a number".into());
                    }
                }

                if let Some(busy) = self.busy {
                    ui.label(egui::RichText::new(format!("{busy}…")).weak());
                }
            });

            if let Some(result) = &self.ping_result {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(result).weak().size(13.0));
            }
        });

        // ---- saved configs shortcut -----------------------------------------
        if !configs.is_empty() {
            ui.add_space(12.0);
            ui.label(egui::RichText::new("Quick targets").strong());
            ui.horizontal_wrapped(|ui| {
                for cfg in configs.iter().take(8) {
                    let text = format!("{} ({}:{})", cfg.name, cfg.host, cfg.port);
                    if ui.button(text).clicked() {
                        self.load_target(&cfg.host, cfg.port, cfg.local_port);
                    }
                }
            });
        }

        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(
                "The relay forwards local Minecraft traffic to the target server. \
                 Every state shown here is read live from the native engine.",
            )
            .weak()
            .size(12.0),
        );
    }
}
