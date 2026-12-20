// BM::GitClient — Toolbar with workspace menu, wired async remote ops, and view controls
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::window_chrome;
use crate::app::GitClientApp;
use crate::conf::settings::{FileViewMode, WindowButtonPosition};

pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let visible_idx = app.visible_tab_index();
    let has_repo = visible_idx.is_some();
    let is_busy = app.async_task.is_some();
    let win_controls = app.settings.window_controls;
    let repo_host = app.active_repo_host();
    let active_branch = app.active_branch_name();

    egui::Panel::top("toolbar").show(ui, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            let row_h = ui.spacing().interact_size.y;
            let total_w = ui.available_width().max(1.0);
            ui.allocate_ui_with_layout(
                egui::vec2(total_w, row_h),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    // Right-aligned quick actions (drawn first so left menus never overlap)
                    if win_controls == WindowButtonPosition::Right {
                        ui.add_space(6.0);
                        window_chrome::render_window_controls(ui, WindowButtonPosition::Right);
                        ui.separator();
                    }
                    if let Some(idx) = visible_idx {
                        if ui.small_button("↻ Refresh").clicked() {
                            app.refresh_repo();
                        }
                        if ui
                            .small_button("Insights")
                            .on_hover_text("Repository activity chart & contributor insights")
                            .clicked()
                        {
                            app.insights_dialog.open = true;
                        }

                        if let Some(ref host_repo) = repo_host {
                            let host_color = crate::dialogs::host::provider_color(host_repo.kind);
                            let matched_acc = app.accounts.find_for_host(&host_repo.host).cloned();
                            let pr_term_plural = host_repo.kind.pr_term_plural();
                            let pr_term_singular = host_repo.kind.pr_term_singular();
                            ui.menu_button(
                                egui::RichText::new(format!("{} ▾", host_repo.kind.name()))
                                    .color(host_color)
                                    .strong()
                                    .size(11.5),
                                |ui| {
                                    if ui.button(format!("{}…", pr_term_plural)).clicked() {
                                        app.open_pr_dialog_list();
                                        ui.close();
                                    }
                                    if ui.button(format!("Create {}…", pr_term_singular)).clicked() {
                                        app.open_pr_dialog_create(None);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Open Repository in Browser ↗").clicked() {
                                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                                            host_repo.web_repo_url(),
                                        ));
                                        ui.close();
                                    }
                                    if let Some(ref br) = active_branch {
                                        if ui
                                            .button(format!("Open Branch '{}' ↗", br))
                                            .clicked()
                                        {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                                host_repo.branch_url(br),
                                            ));
                                            ui.close();
                                        }
                                    }
                                    if ui.button("Open Issues ↗").clicked() {
                                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                                            host_repo.issues_url(),
                                        ));
                                        ui.close();
                                    }
                                    let pipe_lbl = match host_repo.kind {
                                        crate::host::HostKind::GitLab => "Open Pipelines ↗",
                                        _ => "Open Actions ↗",
                                    };
                                    if ui.button(pipe_lbl).clicked() {
                                        ui.ctx().open_url(egui::OpenUrl::new_tab(
                                            host_repo.pipelines_url(),
                                        ));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if let Some(ref acc) = matched_acc {
                                        ui.label(
                                            egui::RichText::new(format!("Connected: @{}", acc.username))
                                                .small()
                                                .color(egui::Color32::from_rgb(95, 205, 120)),
                                        );
                                        if ui.button("Accounts Settings…").clicked() {
                                            app.open_accounts_settings();
                                            ui.close();
                                        }
                                    } else if ui
                                        .button(format!(
                                            "Connect {} Account…",
                                            host_repo.kind.name()
                                        ))
                                        .clicked()
                                    {
                                        app.open_accounts_settings();
                                        ui.close();
                                    }
                                },
                            );
                        } else if app.tabs[idx].snapshot.remotes.is_empty() {
                            if ui
                                .small_button("Publish…")
                                .on_hover_text("Create a GitHub or GitLab repository and push this repo")
                                .clicked()
                            {
                                app.open_publish_repo_dialog();
                            }
                        }

                        let has_remotes = !app.tabs[idx].snapshot.remotes.is_empty();
                        enum NetOp {
                            Fetch(bool),
                            Pull(bool),
                            Push(bool, bool),
                        }
                        let mut action_net: Option<NetOp> = None;
                        ui.add_enabled_ui(!is_busy && has_remotes, |ui| {
                            ui.menu_button("▾", |ui| {
                                if ui.button("Push").clicked() {
                                    action_net = Some(NetOp::Push(false, false));
                                    ui.close();
                                }
                                if ui.button("Force Push (with lease)…").clicked() {
                                    action_net = Some(NetOp::Push(true, false));
                                    ui.close();
                                }
                                if ui.button("Push Tags").clicked() {
                                    action_net = Some(NetOp::Push(false, true));
                                    ui.close();
                                }
                            });
                            if ui.button("Push").clicked() {
                                action_net = Some(NetOp::Push(false, false));
                            }

                            ui.menu_button("▾", |ui| {
                                if ui.button("Pull (Merge)").clicked() {
                                    action_net = Some(NetOp::Pull(false));
                                    ui.close();
                                }
                                if ui.button("Pull (Rebase)").clicked() {
                                    action_net = Some(NetOp::Pull(true));
                                    ui.close();
                                }
                            });
                            if ui.button("Pull").clicked() {
                                action_net = Some(NetOp::Pull(false));
                            }

                            ui.menu_button("▾", |ui| {
                                if ui.button("Fetch").clicked() {
                                    action_net = Some(NetOp::Fetch(false));
                                    ui.close();
                                }
                                if ui.button("Fetch & Prune").clicked() {
                                    action_net = Some(NetOp::Fetch(true));
                                    ui.close();
                                }
                            });
                            if ui.button("Fetch").clicked() {
                                action_net = Some(NetOp::Fetch(false));
                            }
                        });
                        match action_net {
                            Some(NetOp::Push(force, tags)) => app.start_push_ext(force, tags),
                            Some(NetOp::Pull(rebase)) => app.start_pull_ext(rebase),
                            Some(NetOp::Fetch(prune)) => app.start_fetch_ext(prune),
                            None => {}
                        }

                        if app.tabs[idx].snapshot.remotes.len() > 1 {
                            let tab = &mut app.tabs[idx];
                            egui::ComboBox::from_id_salt("toolbar_remote_select")
                                .selected_text(&tab.snapshot.active_remote)
                                .width(90.0)
                                .show_ui(ui, |ui| {
                                    for r in &tab.snapshot.remotes {
                                        ui.selectable_value(
                                            &mut tab.snapshot.active_remote,
                                            r.name.clone(),
                                            &r.name,
                                        );
                                    }
                                });
                        } else if let Some(r) = app.tabs[idx].snapshot.remotes.first() {
                            ui.label(
                                egui::RichText::new(&r.name)
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(130, 138, 155)),
                            );
                        }
                    }

                    // Left-aligned menus & view toggles (clipped to remaining width)
                    let rem_w = (ui.available_width() - 4.0).max(1.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(rem_w, row_h),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.shrink_clip_rect(ui.max_rect());
                            if win_controls == WindowButtonPosition::Left {
                                ui.add_space(6.0);
                                window_chrome::render_window_controls(ui, WindowButtonPosition::Left);
                                ui.separator();
                            } else {
                                ui.add_space(4.0);
                            }

                            let brand_resp = ui.add(
                                egui::Label::new(
                                    egui::RichText::new("BM::GitClient")
                                        .strong()
                                        .size(14.0)
                                        .color(egui::Color32::from_rgb(88, 166, 255)),
                                )
                                .sense(if win_controls != WindowButtonPosition::System {
                                    egui::Sense::click_and_drag()
                                } else {
                                    egui::Sense::hover()
                                }),
                            );
                            if win_controls != WindowButtonPosition::System {
                                window_chrome::handle_titlebar_drag(ui, &brand_resp);
                            }

                            ui.separator();

                            // File menu
                            ui.menu_button("File", |ui| {
                if ui.button("Open / Add Repository…").clicked() {
                    app.open_launcher();
                    ui.close();
                }
                if ui.button("Init New Repository…").clicked() {
                    app.init_path = app.open_path.clone();
                    app.show_init_dialog = true;
                    ui.close();
                }
                if ui.button("Clone Repository…").clicked() {
                    app.clone_dialog.error = None;
                    app.clone_dialog.open = true;
                    ui.close();
                }
                ui.separator();
                ui.add_enabled_ui(has_repo, |ui| {
                    if ui.button("Close Active Tab (Ctrl+W)").clicked() {
                        app.close_repo();
                        ui.close();
                    }
                });
                ui.add_enabled_ui(!app.tabs.is_empty(), |ui| {
                    if ui.button("Close All Tabs").clicked() {
                        app.close_all_tabs();
                        ui.close();
                    }
                });
                ui.separator();
                if ui.button("Settings…").clicked() {
                    let repo_path = app
                        .visible_tab_index()
                        .map(|i| std::path::PathBuf::from(&app.tabs[i].path));
                    app.settings_dialog
                        .open_with(app.settings.clone(), repo_path.as_deref());
                    ui.close();
                }
            });

            // Repository menu
            ui.add_enabled_ui(has_repo, |ui| {
                ui.menu_button("Repository", |ui| {
                    ui.add_enabled_ui(!is_busy, |ui| {
                        if ui.button("Fetch").clicked() {
                            app.start_fetch_ext(false);
                            ui.close();
                        }
                        if ui.button("Fetch & Prune").clicked() {
                            app.start_fetch_ext(true);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Pull (Merge)").clicked() {
                            app.start_pull_ext(false);
                            ui.close();
                        }
                        if ui.button("Pull (Rebase)").clicked() {
                            app.start_pull_ext(true);
                            ui.close();
                        }
                        ui.separator();
                        if ui.button("Push").clicked() {
                            app.start_push_ext(false, false);
                            ui.close();
                        }
                        if ui.button("Force Push (with lease)…").clicked() {
                            app.start_push_ext(true, false);
                            ui.close();
                        }
                        if ui.button("Push Tags").clicked() {
                            app.start_push_ext(false, true);
                            ui.close();
                        }
                    });
                    ui.separator();
                    if ui.button("Refresh (F5)").clicked() {
                        app.refresh_repo();
                        ui.close();
                    }
                    if ui.button("Commit…").clicked() {
                        app.commit_dialog.open = true;
                        ui.close();
                    }
                    if ui.button("Stash Changes…").clicked() {
                        app.open_stash_dialog();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("New Branch…").clicked() {
                        app.new_branch_dialog.target_oid = None;
                        app.new_branch_dialog.open = true;
                        ui.close();
                    }
                    if ui.button("New Tag…").clicked() {
                        app.tag_dialog.target_oid = None;
                        app.tag_dialog.open = true;
                        ui.close();
                    }
                    if ui.button("Add Remote…").clicked() {
                        app.remote_dialog.editing = false;
                        app.remote_dialog.name.clear();
                        app.remote_dialog.url.clear();
                        app.remote_dialog.open = true;
                        ui.close();
                    }
                    if let Some(ref host_repo) = repo_host {
                        ui.separator();
                        if ui
                            .button(format!("{}…", host_repo.kind.pr_term_plural()))
                            .clicked()
                        {
                            app.open_pr_dialog_list();
                            ui.close();
                        }
                        if ui
                            .button(format!("Create {}…", host_repo.kind.pr_term_singular()))
                            .clicked()
                        {
                            app.open_pr_dialog_create(None);
                            ui.close();
                        }
                        if ui
                            .button(format!("Open on {} ↗", host_repo.kind.name()))
                            .clicked()
                        {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                host_repo.web_repo_url(),
                            ));
                            ui.close();
                        }
                    } else if let Some(idx) = visible_idx {
                        if app.tabs[idx].snapshot.remotes.is_empty() {
                            if ui.button("Publish to GitHub / GitLab…").clicked() {
                                app.open_publish_repo_dialog();
                                ui.close();
                            }
                        }
                    }
                    ui.separator();
                    if ui.button("Interactive Rebase…").clicked() {
                        if let Some(tab) = app.active_tab_mut() {
                            if let Ok(head_commits) = tab.repo.head_commits() {
                                let count = tab.reorder_state.num_commits.min(head_commits.len());
                                tab.reorder_state.start(&head_commits, count);
                            }
                        }
                        ui.close();
                    }
                    if ui
                        .button("Open in External Editor")
                        .on_hover_text("Open repository folder in $VISUAL/$EDITOR or BM_codium / VSCodium / VS Code")
                        .clicked()
                    {
                        app.open_repo_in_editor();
                        ui.close();
                    }
                });
            });

            // Tools menu
            ui.menu_button("Tools", |ui| {
                if ui.button("GitHub / GitLab Accounts…").clicked() {
                    app.open_accounts_settings();
                    ui.close();
                }
                if ui.button("SSH Keys…").clicked() {
                    app.ssh_dialog.refresh();
                    app.ssh_dialog.open = true;
                    ui.close();
                }
                ui.add_enabled_ui(has_repo, |ui| {
                    if let Some(ref host_repo) = repo_host {
                        if ui
                            .button(format!("{}…", host_repo.kind.pr_term_plural()))
                            .clicked()
                        {
                            app.open_pr_dialog_list();
                            ui.close();
                        }
                    }
                    if ui.button("Search (Ctrl+F)").clicked() {
                        if let Some(tab) = app.active_tab_mut() {
                            tab.show_search = !tab.show_search;
                        }
                        ui.close();
                    }
                    if ui.button("Repository Insights…").clicked() {
                        app.insights_dialog.open = true;
                        ui.close();
                    }
                });
            });

            // Help menu
            ui.menu_button("Help", |ui| {
                if ui.button("Keyboard Shortcuts…").clicked() {
                    app.about_dialog.open_shortcuts();
                    ui.close();
                }
                if ui.button("About…").clicked() {
                    app.about_dialog.open_overview();
                    ui.close();
                }
            });

            // Active repo info & branch scope toggle
            if let Some(idx) = visible_idx {
                let mut do_refresh = false;
                {
                    let tab = &mut app.tabs[idx];
                    if let Some(ref head) = tab.snapshot.head {
                        ui.separator();
                        let label = if tab.snapshot.is_detached {
                            format!("HEAD ({})", head.short_name)
                        } else {
                            head.short_name.clone()
                        };
                        ui.label(
                            egui::RichText::new(label)
                                .size(12.5)
                                .strong()
                                .color(egui::Color32::from_rgb(100, 210, 120)),
                        );
                    }

                    ui.separator();
                    let scope_label = if tab.snapshot.show_all_branches {
                        "All Refs"
                    } else {
                        "Branch"
                    };
                    if ui
                        .selectable_label(tab.snapshot.show_all_branches, scope_label)
                        .on_hover_text("Toggle between all refs and HEAD-only commit graph")
                        .clicked()
                    {
                        tab.snapshot.show_all_branches = !tab.snapshot.show_all_branches;
                        do_refresh = true;
                    }

                    let is_tree = tab.file_view_mode == FileViewMode::Tree;
                    if ui
                        .selectable_label(is_tree, "Tree")
                        .on_hover_text("View changed and working-tree files as a folder tree")
                        .clicked()
                    {
                        tab.file_view_mode = if is_tree {
                            FileViewMode::Flat
                        } else {
                            FileViewMode::Tree
                        };
                    }

                    if tab.fs_changes_detected {
                        ui.separator();
                        if ui
                            .small_button(
                                egui::RichText::new("● Refresh")
                                    .size(11.0)
                                    .color(egui::Color32::from_rgb(235, 190, 75)),
                            )
                            .on_hover_text("Working tree changed — click to refresh")
                            .clicked()
                        {
                            do_refresh = true;
                        }
                    }
                }
                if do_refresh {
                    app.refresh_repo();
                }
            }

            if win_controls != WindowButtonPosition::System {
                let avail = ui.available_size();
                if avail.x > 4.0 {
                    let (_, drag_resp) = ui.allocate_exact_size(
                        egui::vec2(avail.x, row_h),
                        egui::Sense::click_and_drag(),
                    );
                    window_chrome::handle_titlebar_drag(ui, &drag_resp);
                }
            }
                        },
                    );
                },
            );
        });
    });
}
