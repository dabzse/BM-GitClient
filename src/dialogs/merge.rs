// BM::GitClient — Merge dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

pub struct MergeDialog {
    pub open: bool,
    pub branch_name: String,
    pub fast_forward_only: bool,
    pub no_fast_forward: bool,
}

impl Default for MergeDialog {
    fn default() -> Self { Self { open: false, branch_name: String::new(), fast_forward_only: false, no_fast_forward: false } }
}

impl MergeDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<String> {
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
        egui::Window::new("Merge Branch")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Merge '{}' into current branch", self.branch_name));
                ui.add_space(4.0);
                ui.checkbox(&mut self.fast_forward_only, "Fast-forward only");
                ui.checkbox(&mut self.no_fast_forward, "No fast-forward (always create merge commit)");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Merge").clicked() {
                        result = Some(self.branch_name.clone());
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
