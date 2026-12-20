// BM::GitClient — File History dialog
//
// Displays commits that modified a chosen relative path and jumps directly to any commit.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::commit::Commit;
use git2::Oid;

/// Action emitted when the user inspects a commit from [`FileHistoryDialog`].
pub struct FileHistorySelection {
    pub commit_id: Oid,
    pub path: String,
}

/// Modal window listing commit history for a specific file path.
#[derive(Default)]
pub struct FileHistoryDialog {
    pub open: bool,
    pub path: String,
    pub commits: Vec<Commit>,
    pub error: Option<String>,
}

impl FileHistoryDialog {
    pub fn show_for(&mut self, path: String, commits: Vec<Commit>, error: Option<String>) {
        self.open = true;
        self.path = path;
        self.commits = commits;
        self.error = error;
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<FileHistorySelection> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }

        let mut selected: Option<FileHistorySelection> = None;
        let mut still_open = self.open;
        let mut close_clicked = false;

        egui::Window::new(format!("File History — {}", self.path))
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([720.0, 440.0])
            .show(ctx, |ui| {
                if let Some(ref err) = self.error {
                    ui.colored_label(egui::Color32::from_rgb(245, 110, 110), err);
                } else if self.commits.is_empty() {
                    ui.weak("No commits found modifying this path on HEAD.");
                } else {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} commit(s) touching '{}' — click a row to inspect its diff",
                            self.commits.len(),
                            self.path
                        ))
                        .small()
                        .weak(),
                    );
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("file_history_scroll")
                        .max_height(340.0)
                        .show(ui, |ui| {
                            for c in &self.commits {
                                let frame = egui::Frame::default()
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .corner_radius(egui::CornerRadius::same(3));
                                let resp = frame
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(c.short_id())
                                                    .monospace()
                                                    .color(egui::Color32::from_rgb(175, 145, 225)),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(c.summary()).strong(),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            c.author().relative_date(),
                                                        )
                                                        .small()
                                                        .weak(),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(&c.author().name)
                                                            .small(),
                                                    );
                                                },
                                            );
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    selected = Some(FileHistorySelection {
                                        commit_id: c.id(),
                                        path: self.path.clone(),
                                    });
                                }
                            }
                        });
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            });

        self.open = still_open && !close_clicked && selected.is_none();
        selected
    }
}
