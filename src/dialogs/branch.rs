// BM::GitClient — Branch dialogs (new, rename, delete, checkout)
// SPDX-License-Identifier: AGPL-3.0-or-later

/// New branch dialog.
pub struct NewBranchDialog {
    pub open: bool,
    pub name: String,
    pub checkout: bool,
    pub target_oid: Option<git2::Oid>,
    pub error: Option<String>,
}

impl Default for NewBranchDialog {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            checkout: true,
            target_oid: None,
            error: None,
        }
    }
}

impl NewBranchDialog {
    /// Returns `(branch_name, checkout)` if the user clicked Create.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(String, bool)> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            self.target_oid = None;
            self.error = None;
            return None;
        }
        let mut result = None;
        let mut still_open = self.open;
        let mut close_clicked = false;
        egui::Window::new("New Branch")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if let Some(oid) = self.target_oid {
                    let s = oid.to_string();
                    ui.label(
                        egui::RichText::new(format!("At commit {}", &s[..7.min(s.len())]))
                            .monospace()
                            .size(11.0)
                            .color(egui::Color32::from_rgb(155, 165, 185)),
                    );
                }
                ui.label("Branch name:");
                ui.text_edit_singleline(&mut self.name);
                ui.checkbox(&mut self.checkout, "Checkout after creation");
                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err.as_str());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() && !self.name.trim().is_empty() {
                        result = Some((self.name.trim().to_string(), self.checkout));
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        if !still_open || close_clicked {
            self.open = false;
            self.target_oid = None;
            self.error = None;
        }
        result
    }
}

/// Delete branch confirmation dialog.
pub struct DeleteBranchDialog {
    pub open: bool,
    pub branch_name: String,
}

impl Default for DeleteBranchDialog {
    fn default() -> Self { Self { open: false, branch_name: String::new() } }
}

impl DeleteBranchDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> bool {
        if !self.open {
            return false;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return false;
        }
        let mut confirmed = false;
        let mut still_open = self.open;
        let mut close_clicked = false;
        egui::Window::new("Delete Branch")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Delete branch '{}'?", self.branch_name));
                ui.label(egui::RichText::new("This action cannot be undone.").color(egui::Color32::from_rgb(255, 180, 80)));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Delete").clicked() {
                        confirmed = true;
                        close_clicked = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        self.open = still_open && !close_clicked;
        confirmed
    }
}

/// Rename branch dialog.
pub struct RenameBranchDialog {
    pub open: bool,
    pub old_name: String,
    pub new_name: String,
}

impl Default for RenameBranchDialog {
    fn default() -> Self { Self { open: false, old_name: String::new(), new_name: String::new() } }
}

impl RenameBranchDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(String, String)> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }
        let mut result = None;
        let mut still_open = self.open;
        let mut close_clicked = false;
        egui::Window::new("Rename Branch")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Rename '{}':", self.old_name));
                ui.text_edit_singleline(&mut self.new_name);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() && !self.new_name.is_empty() {
                        result = Some((self.old_name.clone(), self.new_name.clone()));
                        close_clicked = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        self.open = still_open && !close_clicked;
        result
    }
}
