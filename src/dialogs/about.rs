// BM::GitClient — About dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::{APP_NAME, APP_VERSION};

const PKG_DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
const PKG_AUTHORS: &str = env!("CARGO_PKG_AUTHORS");
const PKG_LICENSE: &str = env!("CARGO_PKG_LICENSE");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AboutTab {
    #[default]
    Overview,
    Shortcuts,
}

pub struct AboutDialog {
    pub open: bool,
    pub active_tab: AboutTab,
}

impl Default for AboutDialog {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: AboutTab::Overview,
        }
    }
}

impl AboutDialog {
    pub fn open_overview(&mut self) {
        self.active_tab = AboutTab::Overview;
        self.open = true;
    }

    pub fn open_shortcuts(&mut self) {
        self.active_tab = AboutTab::Shortcuts;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }

        if super::close_on_escape(ctx) {
            self.open = false;
            return;
        }

        let tagline = PKG_DESCRIPTION
            .strip_prefix(APP_NAME)
            .map(|s| s.trim_start_matches(|c: char| c == ' ' || c == '—' || c == '-'))
            .unwrap_or(PKG_DESCRIPTION);
        let authors = PKG_AUTHORS.replace(':', ", ");

        let mut still_open = self.open;
        let mut close_clicked = false;

        egui::Window::new(format!("About {}", APP_NAME))
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(450.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let is_dark = ui.visuals().dark_mode;
                let muted = if is_dark {
                    egui::Color32::from_rgb(155, 163, 180)
                } else {
                    egui::Color32::from_rgb(95, 102, 118)
                };
                let accent = egui::Color32::from_rgb(88, 166, 255);

                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.active_tab, AboutTab::Overview, "Overview");
                    ui.selectable_value(
                        &mut self.active_tab,
                        AboutTab::Shortcuts,
                        "Keyboard Shortcuts",
                    );
                });
                ui.separator();
                ui.add_space(6.0);

                match self.active_tab {
                    AboutTab::Overview => {
                        ui.vertical_centered(|ui| {
                            ui.heading(
                                egui::RichText::new(APP_NAME)
                                    .size(28.0)
                                    .strong()
                                    .color(accent),
                            );
                            ui.label(
                                egui::RichText::new(format!("Version {}", APP_VERSION))
                                    .size(12.5)
                                    .color(muted),
                            );
                            ui.add_space(6.0);
                            ui.add(
                                egui::Label::new(egui::RichText::new(tagline).size(13.0)).wrap(),
                            );
                        });

                        ui.add_space(10.0);

                        egui::Frame::default()
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .corner_radius(egui::CornerRadius::same(6))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                egui::Grid::new("about_metadata_grid")
                                    .num_columns(2)
                                    .spacing([14.0, 6.0])
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Author").strong().color(muted),
                                        );
                                        ui.add(
                                            egui::Label::new(if authors.is_empty() {
                                                "—".to_string()
                                            } else {
                                                authors.clone()
                                            })
                                            .wrap(),
                                        );
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("License").strong().color(muted),
                                        );
                                        ui.add(egui::Label::new(PKG_LICENSE).wrap());
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("Built with").strong().color(muted),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(
                                                    "Rust • egui / eframe (glow) • git2 (libgit2) • syntect",
                                                )
                                                .color(muted),
                                            )
                                            .wrap(),
                                        );
                                        ui.end_row();
                                    });
                            });
                    }
                    AboutTab::Shortcuts => {
                        let shortcuts = [
                            ("F5", "Refresh repository status & commit log"),
                            ("Ctrl+T", "Toggle Repository / Workspace launcher"),
                            ("Ctrl+W", "Close active repository tab"),
                            ("Ctrl+Tab / Ctrl+Shift+Tab", "Cycle open repository tabs"),
                            ("Ctrl+F", "Toggle repository search panel"),
                            ("F3 / Shift+F3", "Jump to next / previous diff match"),
                            ("Ctrl+Enter", "Submit commit from summary or description"),
                            ("Ctrl+B", "Show / hide left sidebar"),
                            ("Ctrl+J", "Show / hide bottom diff & inspector panel"),
                            ("Ctrl+G", "Show / hide commit graph lanes"),
                            ("Up / Down", "Navigate commits in history"),
                            ("Drag & Drop", "Drop a repository folder onto window to open"),
                            ("Esc", "Close active dialog"),
                        ];
                        egui::Frame::default()
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                            .inner_margin(egui::Margin::symmetric(12, 10))
                            .corner_radius(egui::CornerRadius::same(6))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                egui::Grid::new("about_shortcuts_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 5.0])
                                    .show(ui, |ui| {
                                        for (key, desc) in shortcuts {
                                            ui.label(
                                                egui::RichText::new(key)
                                                    .monospace()
                                                    .strong()
                                                    .color(accent),
                                            );
                                            ui.label(desc);
                                            ui.end_row();
                                        }
                                    });
                            });
                    }
                }

                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });

        self.open = still_open && !close_clicked;
    }
}
