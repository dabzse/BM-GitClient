// BM::GitClient — Sidebar (branches, tags, remotes, stashes, working tree, log)
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::file_tree;
use crate::app::GitClientApp;
use crate::conf::settings::FileViewMode;
use crate::git::repository::{ConflictSide, FileStatus, FileStatusKind};
use crate::repo_state::WorkingFileTarget;

const STAGED_BLUE: egui::Color32 = egui::Color32::from_rgb(90, 170, 245);

fn status_badge(kind: FileStatusKind, staged: bool) -> (&'static str, egui::Color32) {
    match kind {
        FileStatusKind::New => (
            "A",
            if staged {
                STAGED_BLUE
            } else {
                egui::Color32::from_rgb(80, 200, 110)
            },
        ),
        FileStatusKind::Untracked => ("U", egui::Color32::from_rgb(95, 205, 165)),
        FileStatusKind::Modified => {
            if staged {
                ("S", STAGED_BLUE)
            } else {
                ("M", egui::Color32::from_rgb(225, 185, 75))
            }
        }
        FileStatusKind::Deleted => (
            "D",
            if staged {
                STAGED_BLUE
            } else {
                egui::Color32::from_rgb(235, 95, 95)
            },
        ),
        FileStatusKind::Renamed => ("R", STAGED_BLUE),
        FileStatusKind::Conflicted => ("!", egui::Color32::from_rgb(245, 90, 200)),
        FileStatusKind::Typechange => (
            "T",
            if staged {
                STAGED_BLUE
            } else {
                egui::Color32::from_rgb(175, 150, 240)
            },
        ),
        FileStatusKind::Ignored => ("·", egui::Color32::from_rgb(120, 125, 140)),
    }
}

// Deferred actions collected while iterating immutable snapshot data.
enum SidebarAction {
    CheckoutBranch(String),
    CheckoutRemoteBranch(String),
    MergeBranch(String),
    InspectCommit(git2::Oid),
    OpenRepo(String),
    CheckoutCommit(git2::Oid),
    DeleteTag(String),
    DeleteRemote(String),
    UpdateSubmodule(String),
    StageFiles(Vec<String>),
    UnstageFiles(Vec<String>),
    DiscardFile(String, bool),
    ResolveConflict(String, ConflictSide),
    SelectWorkingFile(WorkingFileTarget),
    StashSave,
    StashApply(usize),
    StashPop(usize),
    StashDrop(usize),
    SetCompareBase(git2::Oid, String),
    CompareCommits(git2::Oid, git2::Oid),
    FileHistory(String),
    BlameHead(String),
    OpenInEditor(String),
    CopyRelativePath(String),
    AddToGitignore(String),
    CreatePrFromBranch(String),
    PublishRepo,
}

pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    let mut action: Option<SidebarAction> = None;
    let default_file_view = app.settings.default_file_view;
    let mut new_default_view: Option<FileViewMode> = None;
    let commit_panel_visible = app.show_commit_panel;
    let mut open_commit_panel = false;
    let repo_host = app.active_repo_host();
    let known_accounts = app.accounts.accounts().to_vec();

    egui::ScrollArea::vertical()
        .id_salt("sidebar_scroll")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
        let tab = &mut app.tabs[tab_idx];
        ui.add(
            egui::Label::new(egui::RichText::new(&tab.display_name).size(14.0).strong())
                .truncate(),
        );
        ui.add_space(4.0);

        // Working Tree (Staged & Unstaged)
        let staged_count = tab.snapshot.working_tree.staged.len();
        let unstaged_count = tab.snapshot.working_tree.unstaged.len();
        let wt_title = format!("Working Tree ({})", staged_count + unstaged_count);
        egui::CollapsingHeader::new(egui::RichText::new(wt_title).strong().size(13.0))
            .default_open(true)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if let Some(m) = file_tree::render_view_mode_toggle(
                        ui,
                        &mut tab.file_view_mode,
                        default_file_view,
                    ) {
                        new_default_view = Some(m);
                    }
                });

                if staged_count == 0 && unstaged_count == 0 {
                    ui.label(
                        egui::RichText::new("Working tree clean")
                            .italics()
                            .size(11.5)
                            .color(egui::Color32::from_rgb(100, 195, 120)),
                    );
                } else {
                    ui.horizontal_wrapped(|ui| {
                        if unstaged_count > 0 && ui.small_button("Stage All").clicked() {
                            let paths = tab
                                .snapshot
                                .working_tree
                                .unstaged
                                .iter()
                                .map(|f| f.path.clone())
                                .collect();
                            action = Some(SidebarAction::StageFiles(paths));
                        }
                        if staged_count > 0 && ui.small_button("Unstage All").clicked() {
                            let paths = tab
                                .snapshot
                                .working_tree
                                .staged
                                .iter()
                                .map(|f| f.path.clone())
                                .collect();
                            action = Some(SidebarAction::UnstageFiles(paths));
                        }
                        if !commit_panel_visible && ui.small_button("Commit Box").clicked() {
                            open_commit_panel = true;
                        }
                    });

                    let file_view_mode = tab.file_view_mode;
                    if staged_count > 0 {
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(format!("Staged ({})", staged_count))
                                .size(11.0)
                                .strong()
                                .color(STAGED_BLUE),
                        );
                        render_working_group(
                            ui,
                            ("sb_staged", &tab.path),
                            &tab.snapshot.working_tree.staged,
                            true,
                            file_view_mode,
                            tab.selected_working_file.as_ref(),
                            &mut action,
                        );
                    }

                    if unstaged_count > 0 {
                        ui.add_space(3.0);
                        ui.label(
                            egui::RichText::new(format!("Unstaged ({})", unstaged_count))
                                .size(11.0)
                                .strong()
                                .color(egui::Color32::from_rgb(225, 185, 80)),
                        );
                        render_working_group(
                            ui,
                            ("sb_unstaged", &tab.path),
                            &tab.snapshot.working_tree.unstaged,
                            false,
                            file_view_mode,
                            tab.selected_working_file.as_ref(),
                            &mut action,
                        );
                    }
                }
            });

        // Local Branches
        let branch_header = format!("Branches ({})", tab.snapshot.local_branches.len());
        egui::CollapsingHeader::new(egui::RichText::new(branch_header).strong().size(13.0))
            .default_open(true)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .show(ui, |ui| {
                for branch in &tab.snapshot.local_branches {
                    let ab = tab.snapshot.branch_ahead_behind.get(&branch.name).copied();
                    let resp = crate::ui::right_left_row(
                        ui,
                        0.0,
                        |ui| {
                            if let Some((ahead, behind)) = ab {
                                if ahead > 0 || behind > 0 {
                                    let mut parts = Vec::new();
                                    if ahead > 0 {
                                        parts.push(format!("↑{}", ahead));
                                    }
                                    if behind > 0 {
                                        parts.push(format!("↓{}", behind));
                                    }
                                    ui.label(
                                        egui::RichText::new(parts.join(" "))
                                            .monospace()
                                            .size(10.0)
                                            .color(egui::Color32::from_rgb(145, 175, 225)),
                                    );
                                }
                            }
                        },
                        |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            let text = if branch.is_head {
                                egui::RichText::new(format!("● {}", branch.name))
                                    .color(egui::Color32::from_rgb(100, 210, 120))
                                    .strong()
                            } else {
                                egui::RichText::new(format!("  {}", branch.name))
                                    .color(egui::Color32::from_rgb(195, 200, 212))
                            };
                            ui.selectable_label(branch.is_head, text)
                        },
                    );
                    if resp.double_clicked() && !branch.is_head {
                        action = Some(SidebarAction::CheckoutBranch(branch.name.clone()));
                    }
                    let branch_oid = branch.target;
                    let branch_name = branch.name.clone();
                    let head_oid = tab.snapshot.head_oid;
                    let compare_base = tab.compare_base.clone();
                    resp.context_menu(|ui| {
                        if !branch.is_head && ui.button("Checkout").clicked() {
                            action = Some(SidebarAction::CheckoutBranch(branch_name.clone()));
                            ui.close();
                        }
                        if !branch.is_head && ui.button("Merge into current…").clicked() {
                            app.merge_dialog.branch_name = branch_name.clone();
                            app.merge_dialog.open = true;
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(format!("Set Compare Base ({})", branch_name)).clicked() {
                            action = Some(SidebarAction::SetCompareBase(branch_oid, branch_name.clone()));
                            ui.close();
                        }
                        if let Some((base_oid, ref base_lbl)) = compare_base {
                            if base_oid != branch_oid
                                && ui.button(format!("Compare {} .. {}", base_lbl, branch_name)).clicked()
                            {
                                action = Some(SidebarAction::CompareCommits(base_oid, branch_oid));
                                ui.close();
                            }
                        }
                        if let Some(h_oid) = head_oid {
                            if h_oid != branch_oid && ui.button("Compare with HEAD").clicked() {
                                action = Some(SidebarAction::CompareCommits(branch_oid, h_oid));
                                ui.close();
                            }
                        }
                        ui.separator();
                        if let Some(ref h) = repo_host {
                            if ui
                                .button(format!("Create {}…", h.kind.pr_term_singular()))
                                .clicked()
                            {
                                action =
                                    Some(SidebarAction::CreatePrFromBranch(branch_name.clone()));
                                ui.close();
                            }
                            if ui
                                .button(format!("Open Branch on {} ↗", h.kind.name()))
                                .clicked()
                            {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(
                                    h.branch_url(&branch_name),
                                ));
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui.button("Rename…").clicked() {
                            app.rename_branch_dialog.old_name = branch_name.clone();
                            app.rename_branch_dialog.new_name = branch_name.clone();
                            app.rename_branch_dialog.open = true;
                            ui.close();
                        }
                        if !branch.is_head && ui.button("Delete…").clicked() {
                            app.delete_branch_dialog.branch_name = branch_name.clone();
                            app.delete_branch_dialog.open = true;
                            ui.close();
                        }
                    });
                }

                ui.add_space(2.0);
                if ui.small_button("＋ New Branch").clicked() {
                    app.new_branch_dialog.target_oid = None;
                    app.new_branch_dialog.open = true;
                }
            });

        // Remotes
        let remote_header = format!("Remotes ({})", tab.snapshot.remotes.len());
        egui::CollapsingHeader::new(egui::RichText::new(remote_header).strong().size(13.0))
            .default_open(false)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .show(ui, |ui| {
                for remote in &tab.snapshot.remotes {
                    egui::CollapsingHeader::new(egui::RichText::new(&remote.name).size(12.0).strong())
                        .default_open(false)
                        .wrap_mode(egui::TextWrapMode::Truncate)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&remote.url)
                                        .size(10.5)
                                        .color(egui::Color32::from_rgb(140, 145, 165)),
                                )
                                .truncate(),
                            );
                            ui.horizontal_wrapped(|ui| {
                                if let Some(h) = crate::host::parse_remote_host(
                                    &remote.name,
                                    &remote.url,
                                    &known_accounts,
                                ) {
                                    if ui
                                        .small_button(format!("Open on {} ↗", h.kind.name()))
                                        .clicked()
                                    {
                                        ui.ctx()
                                            .open_url(egui::OpenUrl::new_tab(h.web_repo_url()));
                                    }
                                }
                                if ui.small_button("Edit URL…").clicked() {
                                    app.remote_dialog.editing = true;
                                    app.remote_dialog.name = remote.name.clone();
                                    app.remote_dialog.url = remote.url.clone();
                                    app.remote_dialog.open = true;
                                }
                                if ui.small_button("Delete").clicked() {
                                    action = Some(SidebarAction::DeleteRemote(remote.name.clone()));
                                }
                            });
                        });
                }
                ui.scope(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for branch in &tab.snapshot.remote_branches {
                        if branch.name.ends_with("/HEAD") {
                            continue;
                        }
                        let resp = ui.selectable_label(
                            false,
                            egui::RichText::new(&branch.name)
                                .size(11.0)
                                .color(egui::Color32::from_rgb(155, 162, 178)),
                        );
                        if resp.double_clicked() {
                            action = Some(SidebarAction::CheckoutRemoteBranch(branch.name.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Checkout as local branch").clicked() {
                                action = Some(SidebarAction::CheckoutRemoteBranch(branch.name.clone()));
                                ui.close();
                            }
                            if ui.button("Merge into current…").clicked() {
                                action = Some(SidebarAction::MergeBranch(branch.name.clone()));
                                ui.close();
                            }
                        });
                    }
                });

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("＋ Add Remote").clicked() {
                        app.remote_dialog.editing = false;
                        app.remote_dialog.name.clear();
                        app.remote_dialog.url.clear();
                        app.remote_dialog.open = true;
                    }
                    if tab.snapshot.remotes.is_empty()
                        && ui
                            .small_button("Publish…")
                            .on_hover_text("Create a remote repo on GitHub or GitLab and push")
                            .clicked()
                    {
                        action = Some(SidebarAction::PublishRepo);
                    }
                });
            });

        // Tags
        let tag_header = format!("Tags ({})", tab.snapshot.tags.len());
        egui::CollapsingHeader::new(egui::RichText::new(tag_header).strong().size(13.0))
            .default_open(false)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .show(ui, |ui| {
                ui.scope(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for tag in &tab.snapshot.tags {
                        let resp = ui.selectable_label(
                            false,
                            egui::RichText::new(&tag.name)
                                .color(egui::Color32::from_rgb(225, 180, 95)),
                        );
                        let resp = if tag.is_annotated {
                            let tip = match (&tag.tagger, &tag.message) {
                                (Some(t), Some(m)) => format!("{}\n{}", t, m.trim()),
                                (None, Some(m)) => m.trim().to_string(),
                                (Some(t), None) => t.to_string(),
                                _ => "Annotated tag".to_string(),
                            };
                            resp.on_hover_text(tip)
                        } else {
                            resp
                        };
                        resp.context_menu(|ui| {
                            if ui.button("Checkout tag commit").clicked() {
                                action = Some(SidebarAction::CheckoutCommit(tag.target));
                                ui.close();
                            }
                            if ui.button("Delete tag").clicked() {
                                action = Some(SidebarAction::DeleteTag(tag.name.clone()));
                                ui.close();
                            }
                        });
                    }
                });
                if tab.snapshot.tags.is_empty() {
                    ui.label(
                        egui::RichText::new("No tags")
                            .italics()
                            .color(egui::Color32::from_rgb(110, 115, 130)),
                    );
                }
                ui.add_space(2.0);
                if ui.small_button("＋ New Tag").clicked() {
                    app.tag_dialog.target_oid = None;
                    app.tag_dialog.open = true;
                }
            });

        // Stashes
        let stash_header = format!("Stashes ({})", tab.snapshot.stashes.len());
        egui::CollapsingHeader::new(egui::RichText::new(stash_header).strong().size(13.0))
            .default_open(false)
            .wrap_mode(egui::TextWrapMode::Truncate)
            .show(ui, |ui| {
                if !tab.snapshot.working_tree.is_clean() && ui.small_button("＋ Stash Changes").clicked() {
                    action = Some(SidebarAction::StashSave);
                }
                if tab.snapshot.stashes.is_empty() {
                    ui.label(
                        egui::RichText::new("No stashes")
                            .italics()
                            .color(egui::Color32::from_rgb(110, 115, 130)),
                    );
                }
                ui.scope(|ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    for stash in &tab.snapshot.stashes {
                        let selected =
                            tab.inspector == crate::repo_state::InspectorTarget::Commit(stash.id);
                        let resp = ui
                            .selectable_label(
                                selected,
                                egui::RichText::new(format!(
                                    "stash@{{{}}} {}",
                                    stash.index, stash.message
                                ))
                                .size(10.5)
                                .color(egui::Color32::from_rgb(185, 165, 225)),
                            );
                        if resp.clicked() {
                            action = Some(SidebarAction::InspectCommit(stash.id));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Inspect diff").clicked() {
                                action = Some(SidebarAction::InspectCommit(stash.id));
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Apply").clicked() {
                                action = Some(SidebarAction::StashApply(stash.index));
                                ui.close();
                            }
                            if ui.button("Pop").clicked() {
                                action = Some(SidebarAction::StashPop(stash.index));
                                ui.close();
                            }
                            if ui.button("Drop…").clicked() {
                                action = Some(SidebarAction::StashDrop(stash.index));
                                ui.close();
                            }
                        });
                    }
                });
            });

        // Submodules (only shown when present)
        if !tab.snapshot.submodules.is_empty() {
            let sub_header = format!("Submodules ({})", tab.snapshot.submodules.len());
            egui::CollapsingHeader::new(egui::RichText::new(sub_header).strong().size(13.0))
                .default_open(false)
                .wrap_mode(egui::TextWrapMode::Truncate)
                .show(ui, |ui| {
                    for sub in &tab.snapshot.submodules {
                        let sub_full_path = tab
                            .repo
                            .workdir()
                            .map(|wd| wd.join(&sub.path).display().to_string());
                        let resp = ui
                            .horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&sub.name)
                                        .size(11.5)
                                        .color(egui::Color32::from_rgb(185, 200, 225)),
                                );
                                if let Some(ref url) = sub.url {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(url)
                                                .size(10.0)
                                                .color(egui::Color32::from_rgb(130, 136, 152)),
                                        )
                                        .truncate(),
                                    );
                                }
                            })
                            .response
                            .interact(egui::Sense::click());
                        if resp.double_clicked() {
                            if let Some(ref full_path) = sub_full_path {
                                action = Some(SidebarAction::OpenRepo(full_path.clone()));
                            }
                        }
                        resp.context_menu(|ui| {
                            if let Some(ref full_path) = sub_full_path {
                                if ui.button("Open Submodule").clicked() {
                                    action = Some(SidebarAction::OpenRepo(full_path.clone()));
                                    ui.close();
                                }
                            }
                            if ui.button("Init / Update").clicked() {
                                action = Some(SidebarAction::UpdateSubmodule(sub.name.clone()));
                                ui.close();
                            }
                        });
                    }
                });
        }

        // Activity Log
        egui::CollapsingHeader::new(egui::RichText::new("Activity Log").strong().size(13.0))
            .default_open(false)
            .show(ui, |ui| {
                let entries = app.activity_log.entries();
                if entries.is_empty() {
                    ui.label(
                        egui::RichText::new("No activity yet")
                            .italics()
                            .color(egui::Color32::from_rgb(110, 115, 130)),
                    );
                }
                for entry in entries.iter().rev().take(20) {
                    let color = match entry.kind {
                        crate::activity_log::LogKind::Error => egui::Color32::from_rgb(255, 100, 100),
                        crate::activity_log::LogKind::Warning => egui::Color32::from_rgb(220, 180, 80),
                        _ => egui::Color32::from_rgb(145, 150, 168),
                    };
                    let ts = entry.timestamp.format("%H:%M:%S");
                    ui.label(
                        egui::RichText::new(format!("[{}] {}", ts, entry.text))
                            .size(10.0)
                            .color(color),
                    );
                }
                if !entries.is_empty() && ui.small_button("Clear log").clicked() {
                    app.activity_log.clear();
                }
            });
    });

    // Execute any deferred view-default or sidebar action
    if open_commit_panel {
        app.show_commit_panel = true;
    }
    if let Some(mode) = new_default_view {
        app.set_default_file_view(mode);
    }
    if let Some(act) = action {
        match act {
            SidebarAction::CheckoutBranch(name) => app.checkout_branch(&name),
            SidebarAction::CheckoutRemoteBranch(name) => app.checkout_remote_branch(&name),
            SidebarAction::MergeBranch(name) => {
                app.merge_dialog.branch_name = name;
                app.merge_dialog.open = true;
            }
            SidebarAction::InspectCommit(oid) => app.select_commit(oid),
            SidebarAction::OpenRepo(path) => app.open_repo(&path),
            SidebarAction::CheckoutCommit(oid) => app.checkout_commit(oid),
            SidebarAction::DeleteTag(name) => app.delete_tag(&name),
            SidebarAction::DeleteRemote(name) => app.request_delete_remote(name),
            SidebarAction::UpdateSubmodule(name) => app.update_submodule(&name),
            SidebarAction::StageFiles(paths) => app.request_stage_files(paths),
            SidebarAction::UnstageFiles(paths) => {
                let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
                app.unstage_files(&refs);
            }
            SidebarAction::DiscardFile(path, untracked) => {
                app.request_discard_files(vec![path], untracked);
            }
            SidebarAction::ResolveConflict(path, side) => app.resolve_conflict(&path, side),
            SidebarAction::SelectWorkingFile(target) => app.select_working_file(target),
            SidebarAction::StashSave => app.open_stash_dialog(),
            SidebarAction::StashApply(i) => app.stash_apply(i),
            SidebarAction::StashPop(i) => app.stash_pop(i),
            SidebarAction::StashDrop(i) => app.request_stash_drop(i),
            SidebarAction::SetCompareBase(oid, lbl) => app.set_compare_base(oid, lbl),
            SidebarAction::CompareCommits(base, target) => app.compare_commits(base, target),
            SidebarAction::FileHistory(p) => app.open_file_history(p),
            SidebarAction::BlameHead(p) => app.blame_working_file_at_head(&p),
            SidebarAction::OpenInEditor(p) => app.open_path_in_editor(&p),
            SidebarAction::CopyRelativePath(p) => {
                ui.ctx().copy_text(p.clone());
                app.set_ok(format!("Copied '{}'", p));
            }
            SidebarAction::AddToGitignore(pattern) => {
                app.add_to_gitignore(&pattern);
            }
            SidebarAction::CreatePrFromBranch(branch) => {
                app.open_pr_dialog_create(Some(branch));
            }
            SidebarAction::PublishRepo => {
                app.open_publish_repo_dialog();
            }
        }
    }
}

fn render_working_group(
    ui: &mut egui::Ui,
    id_scope: (&str, &str),
    files: &[FileStatus],
    staged: bool,
    mode: FileViewMode,
    current_selection: Option<&WorkingFileTarget>,
    action: &mut Option<SidebarAction>,
) {
    let map_click = |click: RowClick| -> SidebarAction {
        match click {
            RowClick::Select(t) => SidebarAction::SelectWorkingFile(t),
            RowClick::ToggleStage(p) => {
                if staged {
                    SidebarAction::UnstageFiles(vec![p])
                } else {
                    SidebarAction::StageFiles(vec![p])
                }
            }
            RowClick::Discard(p, u) => SidebarAction::DiscardFile(p, u),
            RowClick::Resolve(p, s) => SidebarAction::ResolveConflict(p, s),
            RowClick::FileHistory(p) => SidebarAction::FileHistory(p),
            RowClick::BlameHead(p) => SidebarAction::BlameHead(p),
            RowClick::OpenEditor(p) => SidebarAction::OpenInEditor(p),
            RowClick::CopyPath(p) => SidebarAction::CopyRelativePath(p),
            RowClick::Ignore(pat) => SidebarAction::AddToGitignore(pat),
        }
    };

    match mode {
        FileViewMode::Flat => {
            for st in files.iter().take(100) {
                if let Some(click) =
                    render_working_file_row(ui, st, &st.path, staged, current_selection)
                {
                    *action = Some(map_click(click));
                }
            }
        }
        FileViewMode::Tree => {
            let tree = file_tree::build_file_tree(files.iter().take(250).map(|f| (f.path.as_str(), f)));
            file_tree::render_tree(
                ui,
                id_scope,
                &tree,
                action,
                &mut |ui, name, st, act_out| {
                    if let Some(click) =
                        render_working_file_row(ui, st, name, staged, current_selection)
                    {
                        *act_out = Some(map_click(click));
                    }
                },
                &mut |ui, dir_node, act_out| {
                    let count = dir_node.leaf_count();
                    let btn_lbl = if staged { "−" } else { "+" };
                    let tip = if staged {
                        format!("Unstage all {} file(s) in folder '{}'", count, dir_node.full_path)
                    } else {
                        format!("Stage all {} file(s) in folder '{}'", count, dir_node.full_path)
                    };
                    if ui.small_button(btn_lbl).on_hover_text(tip).clicked() {
                        let mut paths = Vec::new();
                        dir_node.collect_leaf_paths(&mut paths);
                        *act_out = Some(if staged {
                            SidebarAction::UnstageFiles(paths)
                        } else {
                            SidebarAction::StageFiles(paths)
                        });
                    }
                },
                &mut |ui, dir_node, act_out| {
                    let label = if staged {
                        "Unstage folder"
                    } else {
                        "Stage folder"
                    };
                    if ui.button(label).clicked() {
                        let mut paths = Vec::new();
                        dir_node.collect_leaf_paths(&mut paths);
                        *act_out = Some(if staged {
                            SidebarAction::UnstageFiles(paths)
                        } else {
                            SidebarAction::StageFiles(paths)
                        });
                        ui.close();
                    }
                },
            );
        }
    }
}

enum RowClick {
    Select(WorkingFileTarget),
    ToggleStage(String),
    Discard(String, bool),
    Resolve(String, ConflictSide),
    FileHistory(String),
    BlameHead(String),
    OpenEditor(String),
    CopyPath(String),
    Ignore(String),
}

fn render_working_file_row(
    ui: &mut egui::Ui,
    st: &FileStatus,
    display_name: &str,
    staged: bool,
    current_selection: Option<&WorkingFileTarget>,
) -> Option<RowClick> {
    let (icon, color) = status_badge(st.status, staged);
    let is_untracked = st.status == FileStatusKind::Untracked;
    let is_conflicted = st.status == FileStatusKind::Conflicted;
    let is_selected = current_selection.map_or(false, |s| s.path == st.path && s.staged == staged);

    let mut result = None;
    let bg = if is_selected {
        egui::Color32::from_rgb(40, 62, 102)
    } else {
        egui::Color32::TRANSPARENT
    };

    let frame = egui::Frame::default()
        .fill(bg)
        .inner_margin(egui::Margin::symmetric(4, 2))
        .corner_radius(egui::CornerRadius::same(3));

    let resp = frame
        .show(ui, |ui| {
            crate::ui::right_left_row(
                ui,
                0.0,
                |ui| {
                    if is_conflicted {
                        if ui.small_button("Theirs").clicked() {
                            result = Some(RowClick::Resolve(st.path.clone(), ConflictSide::Theirs));
                        }
                        if ui.small_button("Ours").clicked() {
                            result = Some(RowClick::Resolve(st.path.clone(), ConflictSide::Ours));
                        }
                    } else {
                        let toggle_lbl = if staged { "−" } else { "+" };
                        if ui
                            .small_button(toggle_lbl)
                            .on_hover_text(if staged {
                                "Unstage whole file (select file to Unstage Hunk / Lines in Diff)"
                            } else {
                                "Stage whole file (select file to Stage Hunk / Lines in Diff)"
                            })
                            .clicked()
                        {
                            result = Some(RowClick::ToggleStage(st.path.clone()));
                        }
                        if !staged
                            && ui
                                .small_button("↺")
                                .on_hover_text("Discard changes")
                                .clicked()
                        {
                            result = Some(RowClick::Discard(st.path.clone(), is_untracked));
                        }
                    }
                },
                |ui| {
                    let left_rect = ui.max_rect();
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(icon)
                                .monospace()
                                .strong()
                                .color(color)
                                .size(11.0),
                        )
                        .selectable(false),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(display_name).size(11.0).color(color),
                        )
                        .selectable(false)
                        .truncate(),
                    );
                    ui.interact(
                        left_rect,
                        ui.scope_id().with(("wt_row", staged, &st.path)),
                        egui::Sense::click(),
                    )
                    .on_hover_text(&st.path)
                },
            )
        })
        .inner;

    if resp.clicked() && result.is_none() {
        result = Some(RowClick::Select(WorkingFileTarget {
            path: st.path.clone(),
            staged,
            is_untracked,
        }));
    }

    resp.context_menu(|ui| {
        if is_conflicted {
            if ui.button("Use Ours").clicked() {
                result = Some(RowClick::Resolve(st.path.clone(), ConflictSide::Ours));
                ui.close();
            }
            if ui.button("Use Theirs").clicked() {
                result = Some(RowClick::Resolve(st.path.clone(), ConflictSide::Theirs));
                ui.close();
            }
            if ui.button("Mark Resolved (Stage)").clicked() {
                result = Some(RowClick::ToggleStage(st.path.clone()));
                ui.close();
            }
        } else {
            let label = if staged { "Unstage" } else { "Stage" };
            if ui.button(label).clicked() {
                result = Some(RowClick::ToggleStage(st.path.clone()));
                ui.close();
            }
            if !staged && ui.button("Discard changes").clicked() {
                result = Some(RowClick::Discard(st.path.clone(), is_untracked));
                ui.close();
            }
        }
        ui.separator();
        if !is_untracked && ui.button("File History…").clicked() {
            result = Some(RowClick::FileHistory(st.path.clone()));
            ui.close();
        }
        if !is_untracked && ui.button("Blame HEAD Version").clicked() {
            result = Some(RowClick::BlameHead(st.path.clone()));
            ui.close();
        }
        if ui.button("Open in Editor").clicked() {
            result = Some(RowClick::OpenEditor(st.path.clone()));
            ui.close();
        }
        if ui.button("Copy Relative Path").clicked() {
            result = Some(RowClick::CopyPath(st.path.clone()));
            ui.close();
        }
        if !staged {
            ui.menu_button("Ignore (.gitignore)", |ui| {
                if ui.button(format!("Ignore '{}'", st.path)).clicked() {
                    result = Some(RowClick::Ignore(st.path.clone()));
                    ui.close();
                }
                let p = std::path::Path::new(&st.path);
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name != st.path && ui.button(format!("Ignore filename '{}'", name)).clicked()
                    {
                        result = Some(RowClick::Ignore(name.to_string()));
                        ui.close();
                    }
                }
                if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
                    let pat = format!("*.{}", ext);
                    if ui.button(format!("Ignore '{}'", pat)).clicked() {
                        result = Some(RowClick::Ignore(pat));
                        ui.close();
                    }
                }
                if let Some(parent) = p.parent().and_then(|s| s.to_str()) {
                    if !parent.is_empty() {
                        let folder_pat = format!("{}/", parent.trim_end_matches('/'));
                        if ui.button(format!("Ignore folder '{}'", folder_pat)).clicked() {
                            result = Some(RowClick::Ignore(folder_pat));
                            ui.close();
                        }
                    }
                }
            });
        }
    });

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_tree_badges_and_staged_blue_colors() {
        assert_eq!(status_badge(FileStatusKind::Untracked, false).0, "U");
        assert_eq!(status_badge(FileStatusKind::New, true), ("A", STAGED_BLUE));
        assert_eq!(status_badge(FileStatusKind::Modified, false).0, "M");
        assert_eq!(status_badge(FileStatusKind::Modified, true), ("S", STAGED_BLUE));
    }
}
