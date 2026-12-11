//! Logs: a live view of the shared native log store.

use super::hhmmss;
use crate::state::{LogFeed, Settings};

pub struct LogsState {
    /// "all" or one of debug|info|warn|error.
    filter: String,
}

impl Default for LogsState {
    fn default() -> Self {
        LogsState {
            filter: "all".to_string(),
        }
    }
}

impl LogsState {
    pub fn ui(&mut self, ui: &mut egui::Ui, feed: &mut LogFeed, settings: &Settings) {
        feed.poll();

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Logs").strong().size(22.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Clear view").clicked() {
                    feed.clear_view();
                }
            });
        });
        ui.label(
            egui::RichText::new("Direct feed from the native engine's bounded log store.")
                .weak()
                .size(13.0),
        );
        ui.add_space(6.0);

        // filter chips (the settings screen's minimum level is preselected)
        ui.horizontal(|ui| {
            let levels = ["all", "debug", "info", "warn", "error"];
            for level in levels {
                ui.selectable_value(&mut self.filter, level.to_string(), level);
            }
            if self.filter == "all" && settings.log_level != "debug" {
                // show the configured minimum as a hint when filter is "all"
                ui.label(
                    egui::RichText::new(format!("(min level: {})", settings.log_level))
                        .weak()
                        .size(11.0),
                );
            }
        });
        ui.add_space(4.0);

        let min_rank = level_rank(&settings.log_level);
        let filter = self.filter.clone();

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .stick_to_bottom(settings.auto_scroll)
                .max_height(ui.available_height() - 8.0)
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    for record in &feed.entries {
                        if filter != "all" && record.level != filter {
                            continue;
                        }
                        if level_rank(&record.level) < min_rank {
                            continue;
                        }
                        shown += 1;
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(hhmmss(record.ts))
                                    .weak()
                                    .size(11.0)
                                    .monospace(),
                            );
                            ui.colored_label(level_color(&record.level), &record.level);
                            ui.label(
                                egui::RichText::new(format!("[{}]", record.tag))
                                    .weak()
                                    .size(12.0),
                            );
                            ui.label(
                                egui::RichText::new(&record.msg).size(12.0).monospace(),
                            );
                        });
                    }
                    if shown == 0 {
                        ui.label(egui::RichText::new("No log entries.").weak());
                    }
                });
        });
    }
}

fn level_rank(level: &str) -> u8 {
    match level {
        "debug" => 0,
        "info" => 1,
        "warn" => 2,
        "error" => 3,
        _ => 0,
    }
}

fn level_color(level: &str) -> egui::Color32 {
    match level {
        "debug" => egui::Color32::from_gray(150),
        "info" => egui::Color32::from_rgb(77, 142, 255),
        "warn" => egui::Color32::from_rgb(255, 196, 0),
        "error" => egui::Color32::from_rgb(255, 92, 92),
        _ => egui::Color32::WHITE,
    }
}
