//! Accounts: real Microsoft accounts (MSA device-code sign-in), selection,
//! token refresh, session-chain checks, rename and sign-out.

use crate::auth_ui::AuthUi;
use crate::theme;
use eframe::egui;

pub fn ui(ui: &mut egui::Ui, auth: &mut AuthUi) {
    let s = theme::scheme();
    ui.add_space(4.0);

    if let Some(err) = &auth.load_error {
        theme::card(ui, |ui| {
            ui.label(
                egui::RichText::new("Account store unavailable")
                    .strong()
                    .size(15.0)
                    .color(s.error),
            );
            ui.label(
                egui::RichText::new(err.clone())
                    .size(13.0)
                    .color(s.on_surface_variant),
            );
        });
    }

    if auth.summaries.is_empty() && auth.load_error.is_none() {
        theme::card(ui, |ui| {
            ui.label(egui::RichText::new("No Microsoft accounts yet").strong().size(16.0));
            ui.label(
                egui::RichText::new(
                    "Sign in with your Microsoft account to obtain a real Minecraft session \
                     chain for servers.",
                )
                .size(13.5)
                .color(s.on_surface_variant),
            );
            ui.add_space(8.0);
            if theme::tonal_button(ui, "Sign in with Microsoft").clicked() {
                auth.begin_login();
            }
        });
    }

    if !auth.summaries.is_empty() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            if theme::tonal_button(ui, "Add Microsoft account").clicked() {
                auth.begin_login();
            }
        });
    }

    for acc in auth.summaries.clone() {
        theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&acc.remark).strong().size(16.0));
                if acc.selected {
                    ui.label(
                        egui::RichText::new("Selected")
                            .strong()
                            .size(13.0)
                            .color(s.primary),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !acc.owns.is_empty() {
                        ui.label(
                            egui::RichText::new("Minecraft")
                                .strong()
                                .size(12.5)
                                .color(s.primary),
                        );
                    } else {
                        ui.label(
                            egui::RichText::new("Not owned")
                                .strong()
                                .size(12.5)
                                .color(s.error),
                        );
                    }
                });
            });

            let desc = match &acc.gamertag {
                Some(name) => format!("{} · {}", name, short(&acc.id)),
                None => short(&acc.id),
            };
            ui.label(
                egui::RichText::new(desc)
                    .size(13.0)
                    .color(s.on_surface_variant),
            );

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if acc.selected {
                    if theme::text_button(ui, "Deselect").clicked() {
                        auth.deselect();
                    }
                } else if theme::text_button(ui, "Select").clicked() {
                    auth.select(&acc.id);
                }
                if theme::text_button(ui, "Session").clicked() {
                    auth.start_session_check(acc.id.clone());
                }
                if theme::text_button(ui, "Refresh").clicked() {
                    auth.start_refresh(acc.id.clone());
                }
                if theme::text_button(ui, "Rename").clicked() {
                    auth.rename_id = Some(acc.id.clone());
                    auth.rename_text = acc.remark.clone();
                }
                if theme::text_button(ui, "Sign out").clicked() {
                    auth.remove(&acc.id);
                }
            });
        });
    }

    // Background-operation status (refresh / session).
    if !auth.op_status.is_empty() {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(
                egui::RichText::new(auth.op_status.clone())
                    .size(13.0)
                    .color(if auth.op_busy { s.primary } else { s.on_surface_variant }),
            );
        });
    }

    // --- Device-code sign-in dialog ---
    let (open, err, code, url, status) = {
        let d = &auth.dialog;
        (
            d.open,
            d.error.clone(),
            d.user_code.clone(),
            d.url.clone(),
            d.status.clone(),
        )
    };
    if open {
        let mut close = false;
        egui::Window::new("Microsoft sign-in")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                if let Some(err) = err {
                    ui.label(egui::RichText::new(err).color(s.error).size(14.0));
                    ui.add_space(8.0);
                    if theme::text_button(ui, "Close").clicked() {
                        close = true;
                    }
                } else {
                    ui.label(
                        egui::RichText::new(status)
                            .size(14.0)
                            .color(s.on_surface_variant),
                    );
                    if !code.is_empty() {
                        ui.add_space(10.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(code)
                                    .strong()
                                    .size(34.0)
                                    .monospace()
                                    .color(s.primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(format!("Enter at {url}"))
                                    .size(13.5)
                                    .color(s.primary),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("Waiting for approval…")
                                    .size(13.0)
                                    .weak(),
                            );
                        });
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::text_button(ui, "Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                }
            });
        if close {
            auth.cancel_login();
        }
    }

    // --- Rename dialog ---
    if let Some(id) = auth.rename_id.clone() {
        let mut save = false;
        let mut cancel = false;
        egui::Window::new("Rename account")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ui.ctx(), |ui| {
                ui.label(
                    egui::RichText::new("Display name")
                        .size(13.0)
                        .color(s.outline),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut auth.rename_text)
                        .desired_width(260.0),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if theme::text_button(ui, "Cancel").clicked() {
                        cancel = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::tonal_button(ui, "Save").clicked() {
                            save = true;
                        }
                    });
                });
            });
        if save {
            let name = auth.rename_text.trim().to_string();
            if !name.is_empty() {
                auth.rename(&id, &name);
            }
            auth.rename_id = None;
        } else if cancel {
            auth.rename_id = None;
        }
    }
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}
