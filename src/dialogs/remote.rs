// BM::GitClient — Remote dialog (add/edit)
// SPDX-License-Identifier: AGPL-3.0-or-later

pub struct RemoteDialog {
    pub open: bool,
    pub name: String,
    pub url: String,
    pub editing: bool,
}

impl Default for RemoteDialog {
    fn default() -> Self { Self { open: false, name: String::new(), url: String::new(), editing: false } }
}

impl RemoteDialog {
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
        let title = if self.editing { "Edit Remote" } else { "Add Remote" };
        egui::Window::new(title)
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("Name:");
                let _name_edit = ui.add_enabled(!self.editing, egui::TextEdit::singleline(&mut self.name));
                ui.label("URL:");
                ui.text_edit_singleline(&mut self.url);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let btn = if self.editing { "Save" } else { "Add" };
                    if ui.button(btn).clicked() && !self.name.trim().is_empty() && !self.url.trim().is_empty() {
                        result = Some((self.name.trim().to_string(), self.url.trim().to_string()));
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
