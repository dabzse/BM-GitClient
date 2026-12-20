// BM::GitClient — Tag dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

pub struct TagDialog {
    pub open: bool,
    pub name: String,
    pub message: String,
    pub annotated: bool,
    pub target_oid: Option<git2::Oid>,
    pub error: Option<String>,
}

impl Default for TagDialog {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            message: String::new(),
            annotated: true,
            target_oid: None,
            error: None,
        }
    }
}

impl TagDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<(String, Option<String>)> {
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
        egui::Window::new("Create Tag")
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
                ui.label("Tag name:");
                ui.text_edit_singleline(&mut self.name);
                ui.checkbox(&mut self.annotated, "Annotated tag");
                if self.annotated {
                    ui.label("Message:");
                    ui.text_edit_multiline(&mut self.message);
                }
                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err.as_str());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Create").clicked() && !self.name.trim().is_empty() {
                        let msg = if self.annotated && !self.message.trim().is_empty() {
                            Some(self.message.clone())
                        } else {
                            None
                        };
                        result = Some((self.name.trim().to_string(), msg));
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
