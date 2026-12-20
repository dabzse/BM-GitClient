// BM::GitClient — Right-side Commit Panel (summary + counter, description textarea & quick commit)
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::app::GitClientApp;
use crate::dialogs::commit::render_commit_fields;

enum CommitPanelAction {
    Commit(String, bool),
    StageAll(Vec<String>),
    UnstageAll(Vec<String>),
}

/// Render the dedicated right-hand Commit box so Diff & Graph keep full center width.
pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    let mut action: Option<CommitPanelAction> = None;

    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("commit_panel_scroll")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let tab = &mut app.tabs[tab_idx];
                    let staged_count = tab.snapshot.working_tree.staged.len();
                    let unstaged_count = tab.snapshot.working_tree.unstaged.len();
                    let conflicts = tab.snapshot.conflict_count();
                    let head_msg = tab.snapshot.head_commit().map(|c| c.message().to_string());

                    // Header: Title + Amend
                    crate::ui::right_left_row(
                        ui,
                        0.0,
                        |ui| {
                            if ui
                                .checkbox(&mut tab.inline_commit.amend, "Amend")
                                .on_hover_text("Amend the latest commit (HEAD)")
                                .changed()
                            {
                                tab.inline_commit.maybe_prefill_amend(head_msg.as_deref());
                            }
                        },
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new("Commit").strong().size(13.5),
                                )
                                .truncate(),
                            );
                        },
                    );

                    ui.add_space(4.0);

                    // Compact staging status & shortcuts
                    if conflicts > 0 {
                        ui.colored_label(
                            egui::Color32::from_rgb(240, 115, 115),
                            format!("{} conflicted file(s) — resolve before committing", conflicts),
                        );
                    } else if staged_count == 0 && unstaged_count == 0 && !tab.inline_commit.amend
                    {
                        ui.label(
                            egui::RichText::new("Working tree clean")
                                .small()
                                .italics()
                                .color(egui::Color32::from_rgb(100, 195, 120)),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                egui::RichText::new(format!("{} staged", staged_count))
                                    .small()
                                    .color(if staged_count > 0 {
                                        egui::Color32::from_rgb(90, 170, 245)
                                    } else {
                                        ui.visuals().weak_text_color()
                                    }),
                            );
                            ui.label(egui::RichText::new("•").small().weak());
                            ui.label(
                                egui::RichText::new(format!("{} unstaged", unstaged_count))
                                    .small()
                                    .color(if unstaged_count > 0 {
                                        egui::Color32::from_rgb(225, 185, 80)
                                    } else {
                                        ui.visuals().weak_text_color()
                                    }),
                            );
                            if unstaged_count > 0 && ui.small_button("Stage All").clicked() {
                                let paths = tab
                                    .snapshot
                                    .working_tree
                                    .unstaged
                                    .iter()
                                    .map(|f| f.path.clone())
                                    .collect();
                                action = Some(CommitPanelAction::StageAll(paths));
                            }
                            if staged_count > 0 && ui.small_button("Unstage All").clicked() {
                                let paths = tab
                                    .snapshot
                                    .working_tree
                                    .staged
                                    .iter()
                                    .map(|f| f.path.clone())
                                    .collect();
                                action = Some(CommitPanelAction::UnstageAll(paths));
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Summary (with length counter) & Description
                    let ctrl_enter = render_commit_fields(
                        ui,
                        &mut tab.inline_commit,
                        head_msg.as_deref(),
                        8,
                        false,
                    );

                    ui.add_space(8.0);

                    // Commit CTA & Clear
                    let can_commit = conflicts == 0
                        && tab.inline_commit.can_commit()
                        && (staged_count > 0 || tab.inline_commit.amend);
                    let btn_label = if tab.inline_commit.amend {
                        "Amend HEAD".to_string()
                    } else if staged_count > 0 {
                        format!("Commit Changes ({})", staged_count)
                    } else {
                        "Commit (Stage files first)".to_string()
                    };

                    let has_draft = !tab.inline_commit.is_empty();
                    let clear_clicked = crate::ui::right_left_row(
                        ui,
                        28.0,
                        |ui| {
                            if has_draft && ui.button("Clear").clicked() {
                                tab.inline_commit.clear();
                            }
                        },
                        |ui| {
                            let fill = if can_commit {
                                egui::Color32::from_rgb(42, 115, 72)
                            } else {
                                ui.visuals().widgets.inactive.weak_bg_fill
                            };
                            let text = if can_commit {
                                egui::RichText::new(btn_label)
                                    .strong()
                                    .color(egui::Color32::WHITE)
                            } else {
                                egui::RichText::new(btn_label)
                            };
                            let w = ui.available_width().max(1.0);
                            let commit_btn = egui::Button::new(text)
                                .fill(fill)
                                .min_size(egui::vec2(w, 28.0));
                            ui.add_enabled(can_commit, commit_btn).clicked()
                        },
                    );
                    if clear_clicked || (can_commit && ctrl_enter) {
                        action = Some(CommitPanelAction::Commit(
                            tab.inline_commit.to_message(),
                            tab.inline_commit.amend,
                        ));
                    }
                });
        });

    if let Some(act) = action {
        match act {
            CommitPanelAction::Commit(msg, amend) => {
                if app.commit_changes(&msg, amend).is_ok() {
                    if let Some(tab) = app.active_tab_mut() {
                        tab.inline_commit.clear();
                    }
                }
            }
            CommitPanelAction::StageAll(paths) => app.request_stage_files(paths),
            CommitPanelAction::UnstageAll(paths) => {
                let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
                app.unstage_files(&refs);
            }
        }
    }
}
