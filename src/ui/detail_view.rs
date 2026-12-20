// BM::GitClient — Commit & Working Tree detail inspector with Blame heatmap tab
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::{diff_view, file_tree};
use crate::app::GitClientApp;
use crate::conf::settings::FileViewMode;
use crate::git::diff::DiffStatus;
use crate::repo_state::{DetailTab, InspectorTarget};
use git2::Oid;

pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    match app.tabs[tab_idx].inspector.clone() {
        InspectorTarget::None => {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("Select a commit or Working Tree row to inspect changes")
                        .italics()
                        .color(egui::Color32::from_rgb(125, 130, 148)),
                );
            });
        }
        InspectorTarget::WorkingTree => {
            // Working tree files stay in the left sidebar and Commit lives in the
            // right panel, giving the bottom Diff area full horizontal width.
            egui::Frame::central_panel(ui.style()).show(ui, |ui| {
                diff_view::render(app, ui);
            });
        }
        InspectorTarget::Commit(oid) => render_commit_view(app, tab_idx, ui, oid),
        InspectorTarget::Compare { base, target } => {
            render_compare_view(app, tab_idx, ui, base, target);
        }
    }
}

type ChangedFileEntry = (String, DiffStatus, usize, usize);

fn extract_patch_entries(
    patches: &[crate::repo_state::HighlightedPatch],
) -> Vec<ChangedFileEntry> {
    patches
        .iter()
        .map(|hp| {
            (
                hp.patch.path.clone(),
                hp.patch.status,
                hp.patch.stats.additions,
                hp.patch.stats.deletions,
            )
        })
        .collect()
}

fn render_compare_view(
    app: &mut GitClientApp,
    tab_idx: usize,
    ui: &mut egui::Ui,
    base_oid: Oid,
    target_oid: Oid,
) {
    let file_entries: Vec<ChangedFileEntry> = {
        let settings = &app.settings;
        let highlighter = &app.highlighter;
        let tab = &mut app.tabs[tab_idx];
        tab.snapshot
            .ensure_compare_details(&tab.repo, base_oid, target_oid, settings, highlighter)
            .map(|c| extract_patch_entries(&c.patches))
            .unwrap_or_default()
    };

    render_changed_files_and_diff(
        app,
        tab_idx,
        ui,
        ("compare", base_oid, target_oid),
        None,
        Some((base_oid, target_oid)),
        &file_entries,
    );
}

fn render_commit_view(
    app: &mut GitClientApp,
    tab_idx: usize,
    ui: &mut egui::Ui,
    commit_oid: Oid,
) {
    let (cached_hit, fallback) = {
        let settings = &app.settings;
        let highlighter = &app.highlighter;
        let tab = &mut app.tabs[tab_idx];
        tab.snapshot
            .ensure_commit_details(&tab.repo, commit_oid, settings, highlighter);

        let hit = tab
            .snapshot
            .cached_commit
            .as_ref()
            .filter(|c| c.commit_id == commit_oid)
            .map(|details| (details.commit.clone(), extract_patch_entries(&details.patches)));
        let fb = if hit.is_none() {
            tab.snapshot
                .commit_index_by_oid
                .get(&commit_oid)
                .map(|&idx| (tab.snapshot.commits[idx].clone(), Vec::new()))
        } else {
            None
        };
        (hit, fb)
    };

    let (commit, file_entries) = match cached_hit.or(fallback) {
        Some(pair) => pair,
        None => {
            ui.centered_and_justified(|ui| {
                ui.label("Commit not found");
            });
            return;
        }
    };

    render_changed_files_and_diff(
        app,
        tab_idx,
        ui,
        ("commit", commit_oid, Oid::ZERO_SHA1),
        Some(&commit),
        None,
        &file_entries,
    );
}

#[derive(Clone)]
enum FileRowAction {
    Select(usize),
    FileHistory(String),
    ViewBlame(usize),
    OpenInEditor(String),
    CopyPath(String),
}

fn render_changed_files_and_diff(
    app: &mut GitClientApp,
    tab_idx: usize,
    ui: &mut egui::Ui,
    scope_id: (&str, Oid, Oid),
    commit: Option<&crate::git::commit::Commit>,
    compare_oids: Option<(Oid, Oid)>,
    file_entries: &[ChangedFileEntry],
) {
    let available_width = ui.available_width();
    let max_left_width = (available_width - 180.0).max(240.0);
    let left_width = app
        .settings
        .commit_detail_left_width
        .clamp(160.0, max_left_width);
    let host_repo = app.active_repo_host();
    let mut row_action: Option<FileRowAction> = None;
    let default_file_view = app.settings.default_file_view;
    let mut new_default_view: Option<FileViewMode> = None;
    let mut clear_compare = false;

    let left_panel_resp = egui::Panel::left("commit_detail_left_panel")
        .default_size(left_width)
        .min_size(160.0)
        .max_size(max_left_width)
        .resizable(true)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("detail_left")
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    if let Some(c) = commit {
                        render_commit_info(ui, c, host_repo.as_ref());
                    } else if let Some((base, target)) = compare_oids {
                        let b = base.to_string();
                        let t = target.to_string();
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Compare").strong().size(13.0));
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} .. {}",
                                    &b[..7.min(b.len())],
                                    &t[..7.min(t.len())]
                                ))
                                .monospace()
                                .color(egui::Color32::from_rgb(120, 180, 250)),
                            );
                            if ui.small_button("Close Compare").clicked() {
                                clear_compare = true;
                            }
                        });
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(3.0);

                    let tab = &mut app.tabs[tab_idx];
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("Changed Files ({})", file_entries.len()))
                                .strong()
                                .size(12.0),
                        );
                        if let Some(m) = file_tree::render_view_mode_toggle(
                            ui,
                            &mut tab.file_view_mode,
                            default_file_view,
                        ) {
                            new_default_view = Some(m);
                        }
                    });
                    ui.add_space(2.0);

                    let selected_idx = tab.selected_file;
                    match tab.file_view_mode {
                        FileViewMode::Flat => {
                            for (i, (path, status, adds, dels)) in file_entries.iter().enumerate() {
                                if let Some(act) = render_commit_file_row(
                                    ui,
                                    path,
                                    path,
                                    i,
                                    *status,
                                    *adds,
                                    *dels,
                                    selected_idx == Some(i),
                                ) {
                                    row_action = Some(act);
                                }
                            }
                        }
                        FileViewMode::Tree => {
                            let tree = file_tree::build_file_tree(
                                file_entries
                                    .iter()
                                    .enumerate()
                                    .map(|(i, (path, _, _, _))| (path.as_str(), i)),
                            );
                            file_tree::render_tree(
                                ui,
                                ("changed_files", &tab.path, scope_id),
                                &tree,
                                &mut row_action,
                                &mut |ui, name, &i, act_out| {
                                    let (path, status, adds, dels) = &file_entries[i];
                                    if let Some(act) = render_commit_file_row(
                                        ui,
                                        name,
                                        path,
                                        i,
                                        *status,
                                        *adds,
                                        *dels,
                                        selected_idx == Some(i),
                                    ) {
                                        *act_out = Some(act);
                                    }
                                },
                                &mut |_ui, _dir, _act_out| {},
                                &mut |_ui, _dir, _act_out| {},
                            );
                        }
                    }
                });
        });

    let actual_left_w = left_panel_resp.response.rect.width();
    if actual_left_w >= 160.0 && (actual_left_w - app.settings.commit_detail_left_width).abs() > 0.5
    {
        app.settings.commit_detail_left_width = actual_left_w;
        app.mark_layout_dirty();
    }

    if let Some(mode) = new_default_view {
        app.set_default_file_view(mode);
    }
    if clear_compare {
        if let Some(head_oid) = app.tabs[tab_idx].snapshot.head_oid {
            app.select_commit(head_oid);
        } else {
            app.tabs[tab_idx].inspector = InspectorTarget::None;
        }
        return;
    }
    if let Some(act) = row_action {
        match act {
            FileRowAction::Select(i) => {
                app.tabs[tab_idx].selected_file = Some(i);
            }
            FileRowAction::FileHistory(p) => app.open_file_history(p),
            FileRowAction::ViewBlame(i) => {
                app.tabs[tab_idx].selected_file = Some(i);
                app.tabs[tab_idx].detail_tab = DetailTab::Blame;
            }
            FileRowAction::OpenInEditor(p) => app.open_path_in_editor(&p),
            FileRowAction::CopyPath(p) => {
                ui.ctx().copy_text(p.clone());
                app.set_ok(format!("Copied '{}'", p));
            }
        }
    }

    let selected_path = app.tabs[tab_idx]
        .selected_file
        .and_then(|i| file_entries.get(i))
        .map(|(p, _, _, _)| p.clone());

    egui::CentralPanel::default().show(ui, |ui| {
        if let Some(c) = commit {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.tabs[tab_idx].detail_tab, DetailTab::Diff, "Diff");
                ui.selectable_value(&mut app.tabs[tab_idx].detail_tab, DetailTab::Blame, "Blame");
            });
            ui.separator();

            match app.tabs[tab_idx].detail_tab {
                DetailTab::Diff => diff_view::render(app, ui),
                DetailTab::Blame => {
                    if let Some(path) = selected_path {
                        render_blame_view(app, tab_idx, ui, c.id(), &path);
                    } else {
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                egui::RichText::new("Select a file to view blame")
                                    .italics()
                                    .color(egui::Color32::from_rgb(125, 130, 148)),
                            );
                        });
                    }
                }
            }
        } else {
            // Compare view shows Diff directly (blame belongs to single commit revisions).
            diff_view::render(app, ui);
        }
    });
}

fn render_blame_view(
    app: &mut GitClientApp,
    tab_idx: usize,
    ui: &mut egui::Ui,
    commit_oid: Oid,
    path: &str,
) {
    let tab = &mut app.tabs[tab_idx];
    let Some(blame) = tab.snapshot.ensure_blame(&tab.repo, commit_oid, path) else {
        ui.centered_and_justified(|ui| {
            ui.label(
                egui::RichText::new("Blame unavailable for this file (deleted or binary)")
                    .italics()
                    .color(egui::Color32::from_rgb(125, 130, 148)),
            );
        });
        return;
    };

    let lines = blame.lines.clone();
    let min_ts = blame.min_ts;
    let max_ts = blame.max_ts;
    let span = (max_ts - min_ts).max(1) as f32;
    let row_h = 18.0;
    let mut jump_oid: Option<Oid> = None;

    egui::ScrollArea::both()
        .id_salt("blame_scroll")
        .auto_shrink([false; 2])
        .show_rows(ui, row_h, lines.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for bl in &lines[range] {
                let heat = ((bl.timestamp - min_ts) as f32 / span).clamp(0.0, 1.0);
                let gutter_bg = if app.dark_mode {
                    egui::Color32::from_rgb(
                        (34.0 + heat * 62.0) as u8,
                        (38.0 + heat * 12.0) as u8,
                        (56.0 - heat * 20.0) as u8,
                    )
                } else {
                    egui::Color32::from_rgb(
                        (225.0 + heat * 25.0) as u8,
                        (232.0 - heat * 24.0) as u8,
                        (245.0 - heat * 35.0) as u8,
                    )
                };

                ui.horizontal(|ui| {
                    ui.set_min_height(row_h);
                    egui::Frame::default()
                        .fill(gutter_bg)
                        .inner_margin(egui::Margin::symmetric(6, 0))
                        .show(ui, |ui| {
                            ui.set_width(250.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .link(
                                        egui::RichText::new(&bl.short_id)
                                            .monospace()
                                            .size(10.0),
                                    )
                                    .clicked()
                                {
                                    jump_oid = Some(bl.commit_id);
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&bl.author)
                                            .size(10.0)
                                            .color(egui::Color32::from_rgb(190, 200, 215)),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(&bl.date[..10.min(bl.date.len())])
                                                .monospace()
                                                .size(9.5)
                                                .color(egui::Color32::from_rgb(145, 152, 170)),
                                        );
                                    },
                                );
                            });
                        });

                    ui.label(
                        egui::RichText::new(format!(" {:>4} ", bl.line_no))
                            .monospace()
                            .size(10.5)
                            .color(egui::Color32::from_rgb(105, 112, 130)),
                    );
                    ui.label(
                        egui::RichText::new(&bl.content)
                            .monospace()
                            .size(11.5),
                    );
                });
            }
        });

    if let Some(oid) = jump_oid {
        app.select_commit(oid);
        if let Some(tab) = app.active_tab_mut() {
            tab.detail_tab = DetailTab::Diff;
        }
    }
}

fn render_commit_info(
    ui: &mut egui::Ui,
    commit: &crate::git::commit::Commit,
    host_repo: Option<&crate::host::RemoteHostRepo>,
) {
    let id = commit.id().to_string();
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Commit").strong().size(13.0));
        ui.label(
            egui::RichText::new(&id[..12.min(id.len())])
                .monospace()
                .size(11.0)
                .color(egui::Color32::from_rgb(175, 145, 225)),
        );
        if ui.small_button("Copy SHA").clicked() {
            ui.ctx().copy_text(id.clone());
        }
        if let Some(h) = host_repo {
            if ui
                .small_button(format!("Open on {} ↗", h.kind.name()))
                .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(h.commit_url(&id)));
            }
        }
    });

    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new("Author:").strong().size(11.0));
        ui.label(egui::RichText::new(commit.author().to_string()).size(11.0));
        ui.label(
            egui::RichText::new(commit.author().date_string())
                .size(10.0)
                .color(egui::Color32::from_rgb(140, 145, 165)),
        );
    });

    if commit.committer().name != commit.author().name {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Committer:").strong().size(11.0));
            ui.label(egui::RichText::new(commit.committer().to_string()).size(11.0));
        });
    }

    if !commit.parent_ids().is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Parents:").strong().size(11.0));
            for pid in commit.parent_ids() {
                let s = pid.to_string();
                ui.label(
                    egui::RichText::new(&s[..7.min(s.len())])
                        .monospace()
                        .size(10.5)
                        .color(egui::Color32::from_rgb(95, 165, 245)),
                );
            }
        });
    }

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(3.0);

    ui.label(egui::RichText::new(commit.summary()).strong().size(13.0));
    if !commit.body().is_empty() {
        ui.add_space(3.0);
        ui.label(
            egui::RichText::new(commit.body())
                .size(11.5)
                .color(egui::Color32::from_rgb(185, 190, 205)),
        );
    }
}

fn render_commit_file_row(
    ui: &mut egui::Ui,
    display_name: &str,
    full_path: &str,
    idx: usize,
    status: DiffStatus,
    adds: usize,
    dels: usize,
    is_selected: bool,
) -> Option<FileRowAction> {
    let (icon, color) = match status {
        DiffStatus::Added => ("A", egui::Color32::from_rgb(80, 200, 110)),
        DiffStatus::Deleted => ("D", egui::Color32::from_rgb(235, 95, 95)),
        DiffStatus::Modified => ("M", egui::Color32::from_rgb(225, 185, 75)),
        DiffStatus::Renamed => ("R", egui::Color32::from_rgb(90, 170, 245)),
        _ => ("?", egui::Color32::from_rgb(165, 170, 185)),
    };
    let bg = if is_selected {
        egui::Color32::from_rgb(40, 62, 102)
    } else {
        egui::Color32::TRANSPARENT
    };

    let resp = egui::Frame::default()
        .fill(bg)
        .inner_margin(egui::Margin::symmetric(5, 2))
        .corner_radius(egui::CornerRadius::same(3))
        .show(ui, |ui| {
            crate::ui::right_left_row(
                ui,
                0.0,
                |ui| {
                    if dels > 0 {
                        ui.label(
                            egui::RichText::new(format!("-{}", dels))
                                .monospace()
                                .size(10.0)
                                .color(egui::Color32::from_rgb(225, 95, 95)),
                        );
                    }
                    if adds > 0 {
                        ui.label(
                            egui::RichText::new(format!("+{}", adds))
                                .monospace()
                                .size(10.0)
                                .color(egui::Color32::from_rgb(90, 205, 115)),
                        );
                    }
                },
                |ui| {
                    ui.label(
                        egui::RichText::new(icon)
                            .monospace()
                            .strong()
                            .color(color)
                            .size(11.0),
                    );
                    ui.add(
                        egui::Label::new(egui::RichText::new(display_name).size(11.5)).truncate(),
                    );
                },
            );
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_text(full_path);

    let mut out = if resp.clicked() {
        Some(FileRowAction::Select(idx))
    } else {
        None
    };

    resp.context_menu(|ui| {
        if ui.button("File History…").clicked() {
            out = Some(FileRowAction::FileHistory(full_path.to_string()));
            ui.close();
        }
        if ui.button("View Blame").clicked() {
            out = Some(FileRowAction::ViewBlame(idx));
            ui.close();
        }
        if ui.button("Open Working Copy in Editor").clicked() {
            out = Some(FileRowAction::OpenInEditor(full_path.to_string()));
            ui.close();
        }
        if ui.button("Copy Relative Path").clicked() {
            out = Some(FileRowAction::CopyPath(full_path.to_string()));
            ui.close();
        }
    });

    out
}
