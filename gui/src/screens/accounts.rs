//! Accounts: local labels for profiles. No credentials are stored — only
//! id/kind/label/addedAt, mirroring the previous app's account model.

use crate::state::Store;
use super::hhmmss;

pub struct AccountsState {
    add_open: bool,
    kind_microsoft: bool,
    label: String,
}

impl Default for AccountsState {
    fn default() -> Self {
        AccountsState {
            add_open: false,
            kind_microsoft: true,
            label: String::new(),
        }
    }
}

impl AccountsState {
    pub fn ui(&mut self, ui: &mut egui::Ui, store: &mut Store) {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Accounts").strong().size(22.0));
        ui.label(
            egui::RichText::new("Profiles are labels only — no credentials or tokens are stored.")
                .weak()
                .size(13.0),
        );
        ui.add_space(8.0);

        if ui.button("＋ Add account").clicked() {
            self.add_open = true;
            self.label.clear();
        }
        ui.add_space(8.0);

        if store.accounts.is_empty() {
            ui.label(egui::RichText::new("No accounts yet.").weak());
        }

        let mut remove: Option<String> = None;
        for account in &store.accounts {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&account.label).strong());
                    ui.label(
                        egui::RichText::new(format!("[{}]", account.kind))
                            .weak()
                            .size(12.0),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Remove").clicked() {
                            remove = Some(account.id.clone());
                        }
                        ui.label(
                            egui::RichText::new(format!("added {}", hhmmss(account.added_at)))
                                .weak()
                                .size(11.0),
                        );
                    });
                });
            });
            ui.add_space(4.0);
        }

        if let Some(id) = remove {
            store.remove_account(&id);
        }

        // ---- add dialog -----------------------------------------------------
        let mut open = self.add_open;
        egui::Window::new("Add account")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                ui.label("Kind");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.kind_microsoft, true, "microsoft");
                    ui.selectable_value(&mut self.kind_microsoft, false, "offline");
                });
                ui.add_space(6.0);
                ui.label("Label");
                ui.text_edit_singleline(&mut self.label);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_save = !self.label.trim().is_empty();
                    if ui.add_enabled(can_save, egui::Button::new("Save")).clicked() {
                        let kind = if self.kind_microsoft { "microsoft" } else { "offline" };
                        store.add_account(kind, self.label.trim());
                        self.label.clear();
                        self.add_open = false;
                    }
                    if ui.button("Cancel").clicked() {
                        self.add_open = false;
                    }
                });
            });
        self.add_open = open;
    }
}
