// BM::GitClient — Virtualized commit list / log view with DAG graph, filter & context menu
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::commit_graph::{self, ROW_HEIGHT};
use crate::app::GitClientApp;
use crate::repo_state::{
    commit_matches_filter, CommitFilterScope, InspectorTarget, RefBadge, RefBadgeKind,
};
use git2::{Oid, ResetType};

enum CommitRowAction {
    SelectWip,
    SelectCommit(Oid),
    CheckoutCommit(Oid),
    CreateBranchAt(Oid),
    CreateTagAt(Oid),
    CherryPick(Oid),
    Revert(Oid),
    Reset(Oid, ResetType),
    InteractiveRebaseHere(Oid),
    ToggleStar(Oid),
    SetCompareBase(Oid, String),
    CompareCommits(Oid, Oid),
    ClearCompareBase,
    LoadMore(usize),
    CopySha(Oid),
}

fn paint_ref_pill(ui: &mut egui::Ui, badge: &RefBadge) {
    let (bg, fg) = match badge.kind {
        RefBadgeKind::Head => (
            egui::Color32::from_rgb(40, 125, 65),
            egui::Color32::from_rgb(235, 255, 240),
        ),
        RefBadgeKind::LocalBranch => (
            egui::Color32::from_rgb(42, 82, 138),
            egui::Color32::from_rgb(220, 236, 255),
        ),
        RefBadgeKind::RemoteBranch => (
            egui::Color32::from_rgb(56, 62, 82),
            egui::Color32::from_rgb(190, 200, 220),
        ),
        RefBadgeKind::Tag => (
            egui::Color32::from_rgb(120, 88, 32),
            egui::Color32::from_rgb(255, 238, 195),
        ),
    };

    egui::Frame::default()
        .fill(bg)
        .inner_margin(egui::Margin::symmetric(5, 1))
        .corner_radius(egui::CornerRadius::same(3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(&badge.name).size(10.0).strong().color(fg));
        });
}

pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    let repo_host = app.active_repo_host();
    let mut action: Option<CommitRowAction> = None;
    let mut show_graph = app.show_commit_graph;
    let mut jump_to_head = app.scroll_to_head_requested;
    app.scroll_to_head_requested = false;

    {
        let tab = &mut app.tabs[tab_idx];
        let filter_scope = tab.snapshot.commit_filter_scope;
        let filter_query = tab.snapshot.commit_filter.trim();
        let is_filtered =
            !filter_query.is_empty() || filter_scope == CommitFilterScope::Starred;

        let filtered_indices: Vec<usize> = if is_filtered {
            tab.snapshot
                .commits
                .iter()
                .enumerate()
                .filter(|(_, c)| {
                    let cid = c.id();
                    commit_matches_filter(
                        c,
                        tab.snapshot.commit_refs.get(&cid).map(|v| v.as_slice()),
                        tab.snapshot.starred_commits.contains(&cid),
                        filter_scope,
                        filter_query,
                    )
                })
                .map(|(i, _)| i)
                .collect()
        } else {
            (0..tab.snapshot.commits.len()).collect()
        };

        let has_wip =
            !is_filtered && (!tab.snapshot.working_tree.is_clean() || tab.snapshot.is_unborn);
        let has_load_more = !is_filtered && tab.snapshot.has_more_commits;
        let total_rows =
            filtered_indices.len() + usize::from(has_wip) + usize::from(has_load_more);
        let compare_base = tab.compare_base.clone();
        let head_oid = tab.snapshot.head_oid;

        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new("Commit History").size(14.0));
            ui.add_space(6.0);
            egui::ComboBox::from_id_salt("commit_filter_scope")
                .selected_text(tab.snapshot.commit_filter_scope.label())
                .width(78.0)
                .show_ui(ui, |ui| {
                    for scope in CommitFilterScope::ALL {
                        ui.selectable_value(
                            &mut tab.snapshot.commit_filter_scope,
                            scope,
                            scope.label(),
                        );
                    }
                });
            ui.add(
                egui::TextEdit::singleline(&mut tab.snapshot.commit_filter)
                    .hint_text(tab.snapshot.commit_filter_scope.hint())
                    .desired_width(210.0),
            )
            .on_hover_text(
                "Filter commits by message, body, author/email, SHA, branch/tag, or Starred.\nPrefixes: msg:, author:, sha:, ref:, starred:",
            );
            if is_filtered && ui.small_button("✕").clicked() {
                tab.snapshot.commit_filter.clear();
                if tab.snapshot.commit_filter_scope == CommitFilterScope::Starred {
                    tab.snapshot.commit_filter_scope = CommitFilterScope::All;
                }
            }
            if let Some((_, ref base_label)) = compare_base {
                ui.separator();
                ui.label(
                    egui::RichText::new(format!("Compare base: {}", base_label))
                        .small()
                        .color(egui::Color32::from_rgb(120, 180, 250)),
                );
                if ui.small_button("Clear").clicked() {
                    action = Some(CommitRowAction::ClearCompareBase);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .selectable_label(show_graph, "Graph")
                    .on_hover_text("Show or hide the commit graph tree")
                    .clicked()
                {
                    show_graph = !show_graph;
                }
                if head_oid.is_some()
                    && ui
                        .small_button("⌖ HEAD")
                        .on_hover_text("Scroll to and select current HEAD commit")
                        .clicked()
                {
                    jump_to_head = true;
                }
                if tab.snapshot.has_more_commits && ui.small_button("Load +500").clicked() {
                    action = Some(CommitRowAction::LoadMore(500));
                }
                let count_label = if is_filtered {
                    format!("{}/{} commits", filtered_indices.len(), tab.snapshot.commits.len())
                } else if tab.snapshot.has_more_commits {
                    format!("{}+ commits", tab.snapshot.commits.len())
                } else {
                    format!("{} commits", tab.snapshot.commits.len())
                };
                ui.label(
                    egui::RichText::new(count_label)
                        .size(11.0)
                        .color(egui::Color32::from_rgb(130, 138, 155)),
                );
            });
        });

        if total_rows == 0 {
            app.show_commit_graph = show_graph;
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new(if is_filtered {
                        "No commits match filter"
                    } else {
                        "No commits yet"
                    })
                    .italics()
                    .color(egui::Color32::from_rgb(130, 135, 150)),
                );
            });
            return;
        }

        let head_scroll_offset = if jump_to_head {
            head_oid.and_then(|h_oid| {
                filtered_indices
                    .iter()
                    .position(|&ci| tab.snapshot.commits.get(ci).is_some_and(|c| c.id() == h_oid))
                    .map(|pos| {
                        let row = usize::from(has_wip) + pos;
                        (row as f32 * ROW_HEIGHT - ROW_HEIGHT * 2.0).max(0.0)
                    })
            })
        } else {
            None
        };

        let mut scroll_area = egui::ScrollArea::vertical()
            .id_salt("commit_history_scroll")
            .auto_shrink([false; 2]);
        if let Some(offset) = head_scroll_offset {
            scroll_area = scroll_area.vertical_scroll_offset(offset);
        }
        scroll_area.show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                ui.spacing_mut().item_spacing.y = 0.0;

                for row_idx in row_range {
                    if has_wip && row_idx == 0 {
                        let is_selected = tab.inspector == InspectorTarget::WorkingTree;
                        let staged = tab.snapshot.working_tree.staged.len();
                        let unstaged = tab.snapshot.working_tree.unstaged.len();
                        let conflicts = tab.snapshot.conflict_count();
                        let bg = if is_selected {
                            egui::Color32::from_rgb(38, 56, 86)
                        } else {
                            egui::Color32::TRANSPARENT
                        };

                        let row_resp = egui::Frame::default()
                            .fill(bg)
                            .show(ui, |ui| {
                                ui.set_min_height(ROW_HEIGHT);
                                ui.horizontal(|ui| {
                                    let width = (tab.snapshot.graph.max_lanes.clamp(1, 16) as f32)
                                        * commit_graph::LANE_WIDTH
                                        + 10.0;
                                let (g_rect, _) = ui.allocate_exact_size(
                                    egui::vec2(width, ROW_HEIGHT),
                                    egui::Sense::hover(),
                                );
                                let cx = g_rect.left() + 5.0 + commit_graph::LANE_WIDTH * 0.5;
                                let cy = g_rect.center().y;
                                let dot_color = if conflicts > 0 {
                                    egui::Color32::from_rgb(245, 90, 200)
                                } else {
                                    egui::Color32::from_rgb(235, 185, 75)
                                };
                                ui.painter().circle_stroke(
                                    egui::pos2(cx, cy),
                                    commit_graph::DOT_RADIUS + 0.5,
                                    egui::Stroke::new(2.0, dot_color),
                                );

                                ui.label(
                                    egui::RichText::new("WIP")
                                        .monospace()
                                        .strong()
                                        .size(11.0)
                                        .color(dot_color),
                                );
                                let summary = if conflicts > 0 {
                                    format!(
                                        "Working Tree — {} conflict(s), {} staged, {} unstaged",
                                        conflicts, staged, unstaged
                                    )
                                } else if staged + unstaged == 0 {
                                    "Working tree (unborn HEAD)".to_string()
                                } else {
                                    format!("Working Tree — {} staged, {} unstaged", staged, unstaged)
                                };
                                ui.label(
                                    egui::RichText::new(summary)
                                        .size(12.0)
                                        .strong()
                                        .color(egui::Color32::from_rgb(230, 215, 175)),
                                );
                            });
                        })
                        .response
                        .interact(egui::Sense::click());

                    if row_resp.clicked() {
                        action = Some(CommitRowAction::SelectWip);
                    }
                    continue;
                }

                let list_idx = row_idx - usize::from(has_wip);
                if has_load_more && list_idx == filtered_indices.len() {
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        if ui
                            .button(format!(
                                "Load +500 older commits (currently {})…",
                                tab.snapshot.commits.len()
                            ))
                            .clicked()
                        {
                            action = Some(CommitRowAction::LoadMore(500));
                        }
                    });
                    continue;
                }
                let Some(&c_idx) = filtered_indices.get(list_idx) else {
                    continue;
                };
                let Some(commit) = tab.snapshot.commits.get(c_idx) else {
                    continue;
                };
                let cid = commit.id();
                let is_selected = tab.inspector == InspectorTarget::Commit(cid);
                let is_head = tab.snapshot.head_oid == Some(cid);
                let is_starred = tab.snapshot.starred_commits.contains(&cid);
                let bg = if is_selected {
                    egui::Color32::from_rgb(38, 56, 86)
                } else {
                    egui::Color32::TRANSPARENT
                };

                let row_resp = egui::Frame::default()
                    .fill(bg)
                    .show(ui, |ui| {
                        ui.set_min_height(ROW_HEIGHT);
                        ui.horizontal(|ui| {
                            if !is_filtered && show_graph {
                                if let Some(node) = tab.snapshot.graph.nodes.get(c_idx) {
                                    commit_graph::render_graph_cell(
                                        ui,
                                        node,
                                        tab.snapshot.graph.max_lanes,
                                        is_head,
                                        is_selected,
                                    );
                                }
                            } else {
                                ui.add_space(6.0);
                            }

                            if is_starred {
                                ui.label(
                                    egui::RichText::new("★")
                                        .size(11.5)
                                        .color(egui::Color32::from_rgb(245, 200, 70)),
                                );
                            }

                            ui.label(
                                egui::RichText::new(&commit.short_id())
                                    .monospace()
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(175, 145, 225)),
                            );

                            if let Some(badges) = tab.snapshot.commit_refs.get(&cid) {
                                for badge in badges.iter().take(3) {
                                    paint_ref_pill(ui, badge);
                                }
                            }

                            let summary_color = if is_selected {
                                egui::Color32::WHITE
                            } else {
                                egui::Color32::from_rgb(212, 216, 226)
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(commit.summary())
                                        .size(12.0)
                                        .color(summary_color),
                                )
                                .truncate(),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(&commit.author().relative_date())
                                            .size(10.5)
                                            .color(egui::Color32::from_rgb(125, 130, 148)),
                                    );
                                    ui.label(
                                        egui::RichText::new(&commit.author().name)
                                            .size(11.0)
                                            .color(egui::Color32::from_rgb(135, 175, 220)),
                                    );
                                },
                            );
                        });
                    })
                    .response
                    .interact(egui::Sense::click());

                if row_resp.clicked() {
                    action = Some(CommitRowAction::SelectCommit(cid));
                }

                row_resp.context_menu(|ui| {
                    if ui.button("Checkout commit (detached HEAD)").clicked() {
                        action = Some(CommitRowAction::CheckoutCommit(cid));
                        ui.close();
                    }
                    if ui.button("Create Branch here…").clicked() {
                        action = Some(CommitRowAction::CreateBranchAt(cid));
                        ui.close();
                    }
                    if ui.button("Create Tag here…").clicked() {
                        action = Some(CommitRowAction::CreateTagAt(cid));
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Cherry-pick into HEAD").clicked() {
                        action = Some(CommitRowAction::CherryPick(cid));
                        ui.close();
                    }
                    if ui.button("Revert commit").clicked() {
                        action = Some(CommitRowAction::Revert(cid));
                        ui.close();
                    }
                    ui.menu_button("Reset current branch here", |ui| {
                        if ui.button("Soft (keep staged)").clicked() {
                            action = Some(CommitRowAction::Reset(cid, ResetType::Soft));
                            ui.close();
                        }
                        if ui.button("Mixed (keep working tree)").clicked() {
                            action = Some(CommitRowAction::Reset(cid, ResetType::Mixed));
                            ui.close();
                        }
                        if ui.button("Hard (discard changes)").clicked() {
                            action = Some(CommitRowAction::Reset(cid, ResetType::Hard));
                            ui.close();
                        }
                    });
                    if ui.button("Interactive Rebase up to here…").clicked() {
                        action = Some(CommitRowAction::InteractiveRebaseHere(cid));
                        ui.close();
                    }
                    ui.separator();
                    let short = commit.short_id();
                    if ui.button(format!("Set Compare Base ({})", short)).clicked() {
                        action = Some(CommitRowAction::SetCompareBase(cid, short.clone()));
                        ui.close();
                    }
                    if let Some((base_oid, ref base_lbl)) = compare_base {
                        if base_oid != cid
                            && ui.button(format!("Compare {} .. {}", base_lbl, short)).clicked()
                        {
                            action = Some(CommitRowAction::CompareCommits(base_oid, cid));
                            ui.close();
                        }
                    }
                    if let Some(h_oid) = head_oid {
                        if h_oid != cid && ui.button("Compare with HEAD").clicked() {
                            action = Some(CommitRowAction::CompareCommits(cid, h_oid));
                            ui.close();
                        }
                    }
                    ui.separator();
                    let star_label = if is_starred { "Unstar commit" } else { "Star commit" };
                    if ui.button(star_label).clicked() {
                        action = Some(CommitRowAction::ToggleStar(cid));
                        ui.close();
                    }
                    if ui.button("Copy full SHA").clicked() {
                        action = Some(CommitRowAction::CopySha(cid));
                        ui.close();
                    }
                    if let Some(ref host_repo) = repo_host {
                        let sha = cid.to_string();
                        if ui
                            .button(format!("Open Commit on {} ↗", host_repo.kind.name()))
                            .clicked()
                        {
                            ui.ctx()
                                .open_url(egui::OpenUrl::new_tab(host_repo.commit_url(&sha)));
                            ui.close();
                        }
                        if ui.button("Copy Host Commit URL").clicked() {
                            ui.ctx().copy_text(host_repo.commit_url(&sha));
                            ui.close();
                        }
                    }
                });
            }
        });
        if jump_to_head {
            if let Some(h_oid) = head_oid {
                action = Some(CommitRowAction::SelectCommit(h_oid));
            }
        }
    }

    app.show_commit_graph = show_graph;

    if let Some(act) = action {
        match act {
            CommitRowAction::SelectWip => app.select_working_tree(),
            CommitRowAction::SelectCommit(oid) => app.select_commit(oid),
            CommitRowAction::CheckoutCommit(oid) => app.checkout_commit(oid),
            CommitRowAction::CreateBranchAt(oid) => {
                app.new_branch_dialog.target_oid = Some(oid);
                app.new_branch_dialog.open = true;
            }
            CommitRowAction::CreateTagAt(oid) => {
                app.tag_dialog.target_oid = Some(oid);
                app.tag_dialog.open = true;
            }
            CommitRowAction::CherryPick(oid) => app.request_cherry_pick_commit(oid),
            CommitRowAction::Revert(oid) => app.request_revert_commit(oid),
            CommitRowAction::Reset(oid, kind) => app.request_reset_to_commit(oid, kind),
            CommitRowAction::InteractiveRebaseHere(oid) => app.start_interactive_rebase_to(oid),
            CommitRowAction::ToggleStar(oid) => app.toggle_star(oid),
            CommitRowAction::SetCompareBase(oid, lbl) => app.set_compare_base(oid, lbl),
            CommitRowAction::CompareCommits(base, target) => app.compare_commits(base, target),
            CommitRowAction::ClearCompareBase => app.clear_compare_base(),
            CommitRowAction::LoadMore(extra) => app.load_more_commits(extra),
            CommitRowAction::CopySha(oid) => {
                ui.ctx().copy_text(oid.to_string());
                app.set_ok(format!("Copied SHA {}", &oid.to_string()[..7]));
            }
        }
    }
}
