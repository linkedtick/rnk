//! Relay configurations: saved targets with full CRUD. "Load" pushes a
//! config into the dashboard's connection card.

use super::{hhmmss, dashboard::DashState};
use crate::state::Store;

pub struct ConfigsState {
    add_open: bool,
    name: String,
    host: String,
    port: String,
    local_port: String,
    form_error: Option<String>,
}

impl Default for ConfigsState {
    fn default() -> Self {
        ConfigsState {
            add_open: false,
            name: String::new(),
            host: String::new(),
            port: "19132".to_string(),
            local_port: "19132".to_string(),
            form_error: None,
        }
    }
}

impl ConfigsState {
    pub fn ui(&mut self, ui: &mut egui::Ui, store: &mut Store, dash: &mut DashState) {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Configurations").strong().size(22.0));
        ui.label(
            egui::RichText::new("Saved relay targets. Load one to prefill the dashboard.")
                .weak()
                .size(13.0),
        );
        ui.add_space(8.0);

        if ui.button("＋ New configuration").clicked() {
            self.add_open = true;
            self.name.clear();
            self.host.clear();
            self.port = "19132".to_string();
            self.local_port = "19132".to_string();
            self.form_error = None;
        }
        ui.add_space(8.0);

        if store.configs.is_empty() {
            ui.label(egui::RichText::new("No configurations yet.").weak());
        }

        let mut remove: Option<String> = None;
        let mut load: Option<(String, u16, u16)> = None;
        for cfg in &store.configs {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&cfg.name).strong());
                        ui.label(
                            egui::RichText::new(format!(
                                "{}:{}  →  127.0.0.1:{}",
                                cfg.host, cfg.port, cfg.local_port
                            ))
                            .weak()
                            .size(12.0)
                            .monospace(),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Delete").clicked() {
                            remove = Some(cfg.id.clone());
                        }
                        if ui.small_button("Load").clicked() {
                            load = Some((cfg.host.clone(), cfg.port, cfg.local_port));
                        }
                        ui.label(
                            egui::RichText::new(format!("{}", hhmmss(cfg.created_at)))
                                .weak()
                                .size(11.0),
                        );
                    });
                });
            });
            ui.add_space(4.0);
        }

        if let Some(id) = remove {
            store.remove_config(&id);
        }
        if let Some((host, port, local_port)) = load {
            dash.load_target(&host, port, local_port);
        }

        // ---- add dialog -----------------------------------------------------
        let mut open = self.add_open;
        egui::Window::new("New configuration")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label("Name");
                ui.text_edit_singleline(&mut self.name);
                ui.add_space(4.0);
                ui.label("Host");
                ui.text_edit_singleline(&mut self.host);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Port");
                    ui.add(egui::TextEdit::singleline(&mut self.port).desired_width(70.0));
                    ui.label("Local port");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.local_port).desired_width(70.0),
                    );
                });
                if let Some(err) = &self.form_error {
                    ui.colored_label(egui::Color32::from_rgb(255, 92, 92), err);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_save =
                        !self.name.trim().is_empty() && !self.host.trim().is_empty();
                    if ui.add_enabled(can_save, egui::Button::new("Save")).clicked() {
                        match (
                            self.port.trim().parse::<u16>(),
                            self.local_port.trim().parse::<u16>(),
                        ) {
                            (Ok(port), Ok(local_port)) => {
                                store.add_config(
                                    self.name.trim(),
                                    self.host.trim(),
                                    port,
                                    local_port,
                                );
                                self.add_open = false;
                                self.form_error = None;
                            }
                            _ => {
                                self.form_error =
                                    Some("ports must be numbers between 1 and 65535".into());
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.add_open = false;
                    }
                });
            });
        self.add_open = open;
    }
}
