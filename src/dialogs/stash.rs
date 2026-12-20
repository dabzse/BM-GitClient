// BM::GitClient — Save Stash dialog (message + untracked toggle)
// SPDX-License-Identifier: AGPL-3.0-or-later

/// Modal dialog for saving working-tree changes into a stash with an optional message.
#[derive(Default)]
pub struct StashDialog {
    pub open: bool,
    pub message: String,
    pub include_untracked: bool,
}

impl StashDialog {
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.message.clear();
    }

    /// Returns `Some((message, include_untracked))` when submitted.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(Option<String>, bool)> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }

        let mut submitted = None;
        let mut still_open = self.open;
        let mut close_clicked = false;

        egui::Window::new("Save Stash")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.label("Stash message (optional):");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.message)
                        .hint_text("WIP: description of changes…")
                        .desired_width(f32::INFINITY),
                );
                let enter_pressed =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                ui.add_space(4.0);
                ui.checkbox(&mut self.include_untracked, "Include untracked files");
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if ui.button("Stash Changes").clicked() || enter_pressed {
                        let msg = if self.message.trim().is_empty() {
                            None
                        } else {
                            Some(self.message.trim().to_string())
                        };
                        submitted = Some((msg, self.include_untracked));
                        close_clicked = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });

        self.open = still_open && !close_clicked;
        if submitted.is_some() {
            self.message.clear();
        }
        submitted
    }
}
