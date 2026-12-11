//! Settings: theme, polling behaviour, and log display preferences.

use crate::state::Store;

pub struct SettingsState;

impl SettingsState {
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, store: &mut Store) {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Settings").strong().size(22.0));
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            ui.label(egui::RichText::new("Appearance").strong());
            let was_dark = store.settings.dark_theme;
            ui.checkbox(&mut store.settings.dark_theme, "Dark theme");
            if store.settings.dark_theme != was_dark {
                apply_theme(ctx, store.settings.dark_theme);
                store.save_settings();
            }
            ui.separator();

            ui.label(egui::RichText::new("Engine polling").strong());
            let mut poll = store.settings.poll_interval_ms;
            let changed = ui
                .add(
                    egui::Slider::new(&mut poll, 250..=10_000)
                        .logarithmic(true)
                        .text("status poll interval (ms)"),
                )
                .changed();
            if changed {
                store.settings.poll_interval_ms = poll;
                store.save_settings();
            }
            if ui
                .checkbox(&mut store.settings.low_power, "Low power mode (slower polling)")
                .changed()
            {
                store.save_settings();
            }
            ui.separator();

            ui.label(egui::RichText::new("Logs").strong());
            ui.horizontal(|ui| {
                ui.label("Minimum level");
                for level in ["debug", "info", "warn", "error"] {
                    ui.selectable_value(
                        &mut store.settings.log_level,
                        level.to_string(),
                        level,
                    );
                }
            });
            if ui
                .checkbox(&mut store.settings.auto_scroll, "Auto-scroll logs")
                .changed()
            {
                store.save_settings();
            }
        });

        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(
                "Settings are written to JSON in the app's internal storage. \
                 No credentials or tokens are ever persisted.",
            )
            .weak()
            .size(12.0),
        );
    }
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    if dark {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(0x14, 0x18, 0x1f);
        visuals.window_fill = egui::Color32::from_rgb(0x16, 0x1b, 0x23);
        visuals.selection.bg_fill = egui::Color32::from_rgb(0x4d, 0x8e, 0xff);
        ctx.set_visuals(visuals);
    } else {
        let mut visuals = egui::Visuals::light();
        visuals.selection.bg_fill = egui::Color32::from_rgb(0x4d, 0x8e, 0xff);
        ctx.set_visuals(visuals);
    }
}
