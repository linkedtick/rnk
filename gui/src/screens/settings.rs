//! Settings — Material rows (label + description + control), ProtoHax
//! style.

use crate::state::Store;
use crate::theme;
use eframe::egui;

pub struct SettingsState;

impl SettingsState {
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, store: &mut Store) {
        let s = theme::scheme();
        ui.add_space(4.0);

        // Appearance
        self.row(
            ui,
            "Appearance",
            "Material You palette in dark or light.",
            |ui| {
                let was = store.settings.dark_theme;
                if ui
                    .checkbox(&mut store.settings.dark_theme, "Dark theme")
                    .changed()
                    && store.settings.dark_theme != was
                {
                    theme::apply_theme(ctx, store.settings.dark_theme);
                    store.save_settings();
                }
            },
        );

        // Polling
        self.row(
            ui,
            "Engine polling",
            "How often the UI refreshes relay status.",
            |ui| {
                let mut poll = store.settings.poll_interval_ms;
                if ui
                    .add(
                        egui::Slider::new(&mut poll, 250..=10_000)
                            .logarithmic(true)
                            .text("interval ms"),
                    )
                    .changed()
                {
                    store.settings.poll_interval_ms = poll;
                    store.save_settings();
                }
                if ui
                    .checkbox(&mut store.settings.low_power, "Low power (slower polling)")
                    .changed()
                {
                    store.save_settings();
                }
            },
        );

        // Logs
        self.row(
            ui,
            "Logs",
            "Minimum level shown and scroll behaviour.",
            |ui| {
                ui.horizontal(|ui| {
                    for level in ["debug", "info", "warn", "error"] {
                        if ui
                            .selectable_value(
                                &mut store.settings.log_level,
                                level.to_string(),
                                level,
                            )
                            .changed()
                        {
                            store.save_settings();
                        }
                    }
                });
                if ui
                    .checkbox(&mut store.settings.auto_scroll, "Auto-scroll")
                    .changed()
                {
                    store.save_settings();
                }
            },
        );

        // Security note
        self.row(
            ui,
            "Account security",
            "Microsoft tokens are stored encrypted with AES-256-GCM in app storage.",
            |_ui| {},
        );

        // Target Minecraft version
        self.row(
            ui,
            "Target Minecraft version",
            "Version the relay advertises. Only 1.21.111.1 and 1.26.66.1 are supported.",
            |ui| {
                let mut changed = false;
                for v in ["1.21.111.1", "1.26.66.1"] {
                    if ui
                        .selectable_value(&mut store.settings.target_version, v.to_string(), v)
                        .changed()
                    {
                        changed = true;
                    }
                }
                if changed {
                    store.save_settings();
                }
            },
        );

        // Floating overlay above Minecraft (one-tap access)
        self.row(
            ui,
            "Floating overlay",
            "Shows a small \"M\" button above other apps (needs \"Display over other apps\" permission).",
            |ui| {
                if ui.button("Open permission settings").clicked() {
                    let _ = crate::mc_detect::open_overlay_settings();
                }
            },
        );

        // About
        self.row(
            ui,
            "About",
            &format!(
                "Bedrock Relay Client v{} — MIT licensed, written entirely in Rust.",
                env!("CARGO_PKG_VERSION")
            ),
            |_ui| {},
        );

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(
                egui::RichText::new("No analytics. No telemetry. No third-party SDKs.")
                    .size(12.0)
                    .color(s.outline),
            );
        });
    }

    fn row<R>(
        &self,
        ui: &mut egui::Ui,
        name: &str,
        desc: &str,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) {
        let s = theme::scheme();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(name).strong().size(15.5));
                ui.label(
                    egui::RichText::new(desc)
                        .size(13.0)
                        .color(s.on_surface_variant),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.vertical(|ui| {
                    add(ui);
                });
            });
        });
        ui.add_space(8.0);
    }
}
