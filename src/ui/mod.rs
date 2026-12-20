// BM::GitClient — UI module (master render, repo tabs, status bar, dialogs)
//
// SPDX-License-Identifier: AGPL-3.0-or-later

mod toolbar;
mod sidebar;
mod commit_list;
mod detail_view;
mod diff_view;
mod commit_panel;
pub mod syntax;
pub mod search_panel;
pub mod reorder;
pub mod commit_graph;
mod start_screen;
mod window_chrome;
mod file_tree;
pub mod insights;

use crate::app::GitClientApp;
use crate::conf::fonts;
use crate::conf::settings::WindowButtonPosition;
use crate::git::remote::Remote;

/// Top-level render function — dispatches to repo tabs or start/launcher view.
pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    window_chrome::handle_edge_resize(
        &ctx,
        app.settings.window_controls != WindowButtonPosition::System,
    );
    render_dialogs(app, &ctx);

    // Bottom status bar sits at the outer frame so notifications and workspace controls remain visible.
    render_status_bar(app, ui);

    // Keep the top toolbar + repo tab strip visible whenever at least one tab is open
    // (including when the '+' launcher view is active).
    if !app.tabs.is_empty() {
        toolbar::render(app, ui);
        render_repo_tabs(app, ui);
    }

    if let Some(tab_idx) = app.visible_tab_index() {
        render_repo_view(app, tab_idx, ui);
    } else {
        start_screen::render(app, ui);
    }
}

/// Render clickable repository tabs (like GitKraken) with real close (`✕`) buttons and `+`.
fn render_repo_tabs(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let mut clicked_tab: Option<usize> = None;
    let mut closed_tab: Option<usize> = None;
    let mut open_launcher = false;

    egui::Panel::top("repo_tabs_panel").show(ui, |ui| {
        let total_w = ui.available_width().max(1.0);
        let toggle_area_w = 104.0;
        let tabs_w = (total_w - toggle_area_w - 6.0).max(100.0);

        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(tabs_w, 0.0),
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let active_idx = app.active_tab_index();

                    for (idx, tab) in app.tabs.iter().enumerate() {
                        let is_active = !app.show_launcher && active_idx == Some(idx);
                        let dirty = tab.is_dirty();
                        let bg = if is_active {
                            ui.visuals().selection.bg_fill
                        } else {
                            ui.visuals().widgets.inactive.bg_fill
                        };

                        let frame = egui::Frame::default()
                            .fill(bg)
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .corner_radius(egui::CornerRadius::same(4));

                        let hover_tip = format!(
                            "{}\nBranch: {}\nClick to switch, middle-click or ✕ to close",
                            tab.path,
                            tab.head_label()
                        );

                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;

                                let label_color = if is_active {
                                    egui::Color32::WHITE
                                } else {
                                    ui.visuals().text_color()
                                };
                                let branch_color = if is_active {
                                    egui::Color32::from_rgb(220, 232, 250)
                                } else {
                                    egui::Color32::from_rgb(135, 145, 165)
                                };

                                let title = if dirty {
                                    format!("{} ●", tab.display_name)
                                } else {
                                    tab.display_name.clone()
                                };

                                let mut job = egui::text::LayoutJob::default();
                                job.append(
                                    &title,
                                    0.0,
                                    egui::TextFormat {
                                        font_id: egui::FontId::proportional(12.0),
                                        color: label_color,
                                        ..Default::default()
                                    },
                                );
                                job.append(
                                    &format!("  ({})", tab.head_label()),
                                    0.0,
                                    egui::TextFormat {
                                        font_id: egui::FontId::proportional(10.5),
                                        color: branch_color,
                                        ..Default::default()
                                    },
                                );

                                let tab_btn = ui
                                    .add(egui::Button::new(job).frame(false))
                                    .on_hover_text(&hover_tip);

                                let close_btn = ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("✕").size(11.0).color(label_color),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text("Close repository tab (Ctrl+W)");

                                if close_btn.clicked()
                                    || tab_btn.middle_clicked()
                                    || close_btn.middle_clicked()
                                {
                                    closed_tab = Some(idx);
                                } else if tab_btn.clicked() {
                                    clicked_tab = Some(idx);
                                }
                            });
                        });
                    }

                    let launcher_active = app.show_launcher;
                    if ui
                        .selectable_label(launcher_active, "＋ Open / Workspace")
                        .on_hover_text("Open another repository or workspace (Ctrl+T)")
                        .clicked()
                    {
                        if launcher_active {
                            app.back_to_tabs();
                        } else {
                            open_launcher = true;
                        }
                    }
                },
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                if panel_layout_toggle_button(
                    ui,
                    PanelToggleSide::Right,
                    app.show_commit_panel,
                    if app.show_commit_panel {
                        "Hide Right Commit Panel"
                    } else {
                        "Show Right Commit Panel"
                    },
                )
                .clicked()
                {
                    app.show_commit_panel = !app.show_commit_panel;
                }
                if panel_layout_toggle_button(
                    ui,
                    PanelToggleSide::Bottom,
                    app.show_bottom_panel,
                    if app.show_bottom_panel {
                        "Hide Bottom Diff / Inspector Panel"
                    } else {
                        "Show Bottom Diff / Inspector Panel"
                    },
                )
                .clicked()
                {
                    app.show_bottom_panel = !app.show_bottom_panel;
                    if !app.show_bottom_panel && !app.show_top_panel {
                        app.show_top_panel = true;
                    }
                }
                if panel_layout_toggle_button(
                    ui,
                    PanelToggleSide::Top,
                    app.show_top_panel,
                    if app.show_top_panel {
                        "Hide Top Commit History Panel"
                    } else {
                        "Show Top Commit History Panel"
                    },
                )
                .clicked()
                {
                    app.show_top_panel = !app.show_top_panel;
                    if !app.show_top_panel && !app.show_bottom_panel {
                        app.show_bottom_panel = true;
                    }
                }
                if panel_layout_toggle_button(
                    ui,
                    PanelToggleSide::Left,
                    app.show_sidebar,
                    if app.show_sidebar {
                        "Hide Left Sidebar"
                    } else {
                        "Show Left Sidebar"
                    },
                )
                .clicked()
                {
                    app.show_sidebar = !app.show_sidebar;
                }
            });
        });
    });

    if let Some(idx) = closed_tab {
        app.close_tab(idx);
    } else if let Some(idx) = clicked_tab {
        app.switch_tab(idx);
    } else if open_launcher {
        app.open_launcher();
    }
}

/// Bottom status bar for workspace switcher, repo summary, and transient notifications.
fn render_status_bar(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let mut dismiss = false;
    let mut open_ws_dialog = false;

    egui::Panel::bottom("status_bar").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(20.0);

            if let Some(ref task) = app.async_task {
                ui.spinner();
                ui.colored_label(egui::Color32::from_rgb(120, 175, 245), task.kind.label());
                ui.separator();
            }

            if let Some(ref err_text) = app.error_msg {
                ui.colored_label(
                    egui::Color32::from_rgb(245, 110, 110),
                    format!("! {}", err_text),
                );
                if ui.small_button("Dismiss").clicked() {
                    dismiss = true;
                }
            } else if let Some(ref msg) = app.success_msg {
                ui.colored_label(
                    egui::Color32::from_rgb(100, 200, 115),
                    format!("✓ {}", msg),
                );
                if ui.small_button("Dismiss").clicked() {
                    dismiss = true;
                }
            } else if let Some(tab) = app.active_tab() {
                ui.label(
                    egui::RichText::new(&tab.path)
                        .size(11.0)
                        .color(egui::Color32::from_rgb(140, 148, 165)),
                );
            } else {
                ui.label(
                    egui::RichText::new("Ready — open a repository or workspace")
                        .size(11.0)
                        .color(egui::Color32::from_rgb(140, 148, 165)),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ws_label = match &app.settings.active_workspace {
                    Some(name) => format!("Workspace: {}", name),
                    None => "Workspaces…".to_string(),
                };
                if ui
                    .small_button(ws_label)
                    .on_hover_text("Manage or switch Workspaces")
                    .clicked()
                {
                    open_ws_dialog = true;
                }
                if app.tabs.len() > 1 {
                    ui.label(
                        egui::RichText::new(format!("{} open repos", app.tabs.len()))
                            .size(11.0)
                            .color(egui::Color32::from_rgb(135, 142, 160)),
                    );
                }
            });
        });
    });

    if dismiss {
        app.clear_status_notices();
    }
    if open_ws_dialog {
        app.workspace_dialog
            .open_for(app.settings.active_workspace.as_deref(), &app.workspaces);
    }
}

/// Render all dialog windows and process their results.
fn render_dialogs(app: &mut GitClientApp, ctx: &egui::Context) {
    app.about_dialog.show(ctx);
    if let Some(upload_req) = app.ssh_dialog.show(ctx, &app.accounts) {
        app.handle_ssh_upload_request(upload_req);
    }

    let mut host_pr_dlg = std::mem::take(&mut app.host_pr_dialog);
    let pr_action = host_pr_dlg.show(ctx, &app.accounts);
    app.host_pr_dialog = host_pr_dlg;
    if let Some(act) = pr_action {
        app.handle_host_pr_action(act);
    }

    let mut create_repo_dlg = std::mem::take(&mut app.create_repo_dialog);
    let create_repo_action = create_repo_dlg.show(ctx, &app.accounts);
    app.create_repo_dialog = create_repo_dlg;
    if let Some(act) = create_repo_action {
        app.handle_create_repo_action(act);
    }

    if let Some(act) = app.onboarding_dialog.show(ctx) {
        app.handle_onboarding_action(act);
    }

    // Workspaces dialog
    let open_tab_paths: Vec<String> = app.tabs.iter().map(|t| t.path.clone()).collect();
    let recent_items: Vec<(String, String)> = app
        .recent_repos
        .entries()
        .iter()
        .map(|r| (r.display_name.clone(), r.path.clone()))
        .collect();
    if let Some(action) =
        app.workspace_dialog
            .show(ctx, &app.workspaces, &open_tab_paths, &recent_items)
    {
        app.handle_workspace_dialog_action(action);
    }

    // Init Repository dialog (available regardless of active screen)
    if app.show_init_dialog {
        if crate::dialogs::close_on_escape(ctx) {
            app.show_init_dialog = false;
        } else {
            let mut still_open = app.show_init_dialog;
            let mut close_clicked = false;
            egui::Window::new("Initialize Repository")
                .open(&mut still_open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .default_width(440.0)
                .show(ctx, |ui| {
                    ui.label("Directory:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut app.init_path)
                                .desired_width(ui.available_width() - 82.0),
                        );
                        if ui.button("Browse…").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                app.init_path = folder.display().to_string();
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Initialize").clicked() && !app.init_path.trim().is_empty() {
                            let path = app.init_path.trim().to_string();
                            app.init_repo(&path);
                            close_clicked = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            app.show_init_dialog = still_open && !close_clicked;
        }
    }

    let cloning = app.async_task.is_some();
    let mut clone_dlg = std::mem::take(&mut app.clone_dialog);
    let clone_action = clone_dlg.show(ctx, cloning, &app.accounts, &mut app.host_repo_cache);
    app.clone_dialog = clone_dlg;
    if let Some(act) = clone_action {
        app.handle_clone_dialog_action(act);
    }

    // Settings dialog — apply theme, chrome mode & refresh snapshots if saved
    let (settings_saved, account_action) = app.settings_dialog.show(ctx, &app.accounts);
    if let Some(act) = account_action {
        app.handle_account_panel_action(act);
    }
    if settings_saved {
        let old_hide_untracked = app.settings.hide_untracked;
        let old_diff_ws = app.settings.diff.ignore_whitespace;
        let old_diff_ctx = app.settings.diff.context_lines;
        let old_dark = app.dark_mode;
        let old_controls = app.settings.window_controls;
        let old_file_view = app.settings.default_file_view;
        let old_fonts = app.settings.fonts.clone();

        // Preserve live runtime session & geometry sizes across Settings saves
        let live_last_path = app.settings.last_path.clone();
        let live_open_repos = app.settings.last_open_repos.clone();
        let live_active_repo = app.settings.last_active_repo;
        let live_active_ws = app.settings.active_workspace.clone();
        let live_win_size = app.settings.window_size;
        let live_win_pos = app.settings.window_pos;
        let live_win_max = app.settings.window_maximized;
        let live_split = app.settings.graph_split_ratio;
        let live_sb_w = app.settings.sidebar_width;
        let live_cp_w = app.settings.commit_panel_width;
        let live_dl_w = app.settings.commit_detail_left_width;
        let live_vis = (
            app.settings.show_sidebar,
            app.settings.show_top_panel,
            app.settings.show_bottom_panel,
            app.settings.show_commit_panel,
            app.settings.show_commit_graph,
        );

        app.settings = app.settings_dialog.settings.clone();
        app.settings.last_path = live_last_path;
        app.settings.last_open_repos = live_open_repos;
        app.settings.last_active_repo = live_active_repo;
        app.settings.active_workspace = live_active_ws;
        app.settings.window_size = live_win_size;
        app.settings.window_pos = live_win_pos;
        app.settings.window_maximized = live_win_max;
        app.settings.graph_split_ratio = live_split;
        app.settings.sidebar_width = live_sb_w;
        app.settings.commit_panel_width = live_cp_w;
        app.settings.commit_detail_left_width = live_dl_w;
        app.settings.show_sidebar = live_vis.0;
        app.settings.show_top_panel = live_vis.1;
        app.settings.show_bottom_panel = live_vis.2;
        app.settings.show_commit_panel = live_vis.3;
        app.settings.show_commit_graph = live_vis.4;

        app.dark_mode = app.settings.dark_mode;
        if old_fonts != app.settings.fonts {
            fonts::apply_typography(ctx, &app.settings.fonts);
        }
        if old_dark != app.dark_mode {
            GitClientApp::apply_theme(ctx, app.dark_mode);
        }
        if old_controls != app.settings.window_controls {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                app.settings.window_controls == WindowButtonPosition::System,
            ));
        }
        if old_hide_untracked != app.settings.hide_untracked
            || old_diff_ws != app.settings.diff.ignore_whitespace
            || old_diff_ctx != app.settings.diff.context_lines
        {
            app.refresh_all_repos();
        }
        if old_file_view != app.settings.default_file_view {
            for tab in &mut app.tabs {
                tab.file_view_mode = app.settings.default_file_view;
            }
        }
        app.save_settings();
        app.set_ok("Settings saved");
    }

    // Commit dialog
    let head_msg = app
        .active_tab()
        .and_then(|t| t.snapshot.head_commit())
        .map(|c| c.message().to_string());
    if let Some((message, amend)) = app.commit_dialog.show(ctx, head_msg.as_deref()) {
        match app.commit_changes(&message, amend) {
            Ok(()) => {
                app.commit_dialog.open = false;
                app.commit_dialog.draft.clear();
                app.commit_dialog.error = None;
            }
            Err(e) => {
                app.commit_dialog.error = Some(e);
            }
        }
    }

    // New Branch dialog
    if let Some((name, checkout)) = app.new_branch_dialog.show(ctx) {
        let target = app.new_branch_dialog.target_oid;
        match app.create_branch_at(&name, target, checkout) {
            Ok(()) => {
                app.new_branch_dialog.open = false;
                app.new_branch_dialog.name.clear();
                app.new_branch_dialog.target_oid = None;
                app.new_branch_dialog.error = None;
            }
            Err(e) => {
                app.new_branch_dialog.error = Some(e);
            }
        }
    }

    // Delete Branch dialog
    if app.delete_branch_dialog.show(ctx) {
        let name = app.delete_branch_dialog.branch_name.clone();
        app.delete_branch(&name);
    }

    // Rename Branch dialog
    if let Some((old, new)) = app.rename_branch_dialog.show(ctx) {
        app.rename_branch(&old, &new);
    }

    // Tag dialog
    if let Some((name, msg)) = app.tag_dialog.show(ctx) {
        let target = app.tag_dialog.target_oid;
        match app.create_tag_at(&name, target, msg.as_deref()) {
            Ok(()) => {
                app.tag_dialog.open = false;
                app.tag_dialog.name.clear();
                app.tag_dialog.message.clear();
                app.tag_dialog.target_oid = None;
                app.tag_dialog.error = None;
            }
            Err(e) => {
                app.tag_dialog.error = Some(e);
            }
        }
    }

    // Remote dialog (add/edit)
    if let Some((name, url)) = app.remote_dialog.show(ctx) {
        if let Some(tab) = app.active_tab() {
            let res = if app.remote_dialog.editing {
                Remote::set_url(tab.repo.inner(), &name, &url)
                    .map(|()| format!("Remote '{}' updated", name))
            } else {
                Remote::add(tab.repo.inner(), &name, &url)
                    .map(|_| format!("Remote '{}' added", name))
            };
            match res {
                Ok(msg) => {
                    app.refresh_repo();
                    app.set_ok(msg);
                }
                Err(e) => {
                    app.set_err(format!("Remote failed: {}", e));
                }
            }
        }
    }

    // Merge dialog
    if let Some(branch_name) = app.merge_dialog.show(ctx) {
        let ff_only = app.merge_dialog.fast_forward_only;
        let no_ff = app.merge_dialog.no_fast_forward;
        app.request_merge_branch(branch_name, ff_only, no_ff);
    }

    // Confirmation dialog (prompts & destructive operations)
    if let Some(action) = app.confirm_dialog.show(ctx) {
        app.execute_confirmed(action);
    }

    // HTTPS credential prompt dialog
    if let Some(submitted) = app.auth_dialog.show(ctx) {
        app.apply_submitted_auth(submitted);
    }

    // Stash Save dialog
    if let Some((msg, include_untracked)) = app.stash_dialog.show(ctx) {
        app.stash_save_with_flags(msg.as_deref(), include_untracked);
    }

    // File History dialog (jump to selected commit + path)
    if let Some(sel) = app.file_history_dialog.show(ctx) {
        app.select_commit(sel.commit_id);
        let settings = app.settings.clone();
        if let Some(tab_idx) = app.active_tab_index() {
            let highlighter = &app.highlighter;
            let tab = &mut app.tabs[tab_idx];
            let file_idx = tab
                .snapshot
                .ensure_commit_details(&tab.repo, sel.commit_id, &settings, highlighter)
                .and_then(|d| d.patches.iter().position(|p| p.patch.path == sel.path));
            tab.selected_file = file_idx.or(Some(0));
            tab.detail_tab = crate::repo_state::DetailTab::Diff;
        }
    }

    // Repository Insights visualization dialog
    let mut insights_dlg = std::mem::take(&mut app.insights_dialog);
    insights_dlg.show(app, ctx);
    app.insights_dialog = insights_dlg;
}

/// Render the active repository tab view (banners + sidebar + content).
fn render_repo_view(app: &mut GitClientApp, tab_idx: usize, ui: &mut egui::Ui) {
    // Ongoing Merge / Rebase / Cherry-pick / Conflict banner
    let has_ongoing = app.tabs[tab_idx].snapshot.has_ongoing_state()
        || app.tabs[tab_idx].snapshot.conflict_count() > 0;
    if has_ongoing {
        let state_label = match app.tabs[tab_idx].snapshot.repo_state {
            Some(git2::RepositoryState::Merge) => "Merge in progress",
            Some(git2::RepositoryState::Revert)
            | Some(git2::RepositoryState::RevertSequence) => "Revert in progress",
            Some(git2::RepositoryState::CherryPick)
            | Some(git2::RepositoryState::CherryPickSequence) => "Cherry-pick in progress",
            Some(git2::RepositoryState::Rebase)
            | Some(git2::RepositoryState::RebaseInteractive)
            | Some(git2::RepositoryState::RebaseMerge) => "Rebase in progress",
            _ => "Operation in progress",
        };
        let conflicts = app.tabs[tab_idx].snapshot.conflict_count();

        egui::Panel::top("ongoing_op_panel").show(ui, |ui| {
            ui.horizontal(|ui| {
                let text = if conflicts > 0 {
                    format!("{} — {} conflicted file(s)", state_label, conflicts)
                } else {
                    format!("{} — ready to commit or abort", state_label)
                };
                ui.colored_label(egui::Color32::from_rgb(245, 185, 75), text);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Abort").clicked() {
                        app.abort_ongoing_op();
                    }
                    if conflicts == 0 && ui.small_button("Commit…").clicked() {
                        if let Some(msg) = app.tabs[tab_idx].repo.message() {
                            app.commit_dialog.draft.set_from_message(&msg);
                        }
                        app.commit_dialog.open = true;
                    }
                    if ui.small_button("Inspect Working Tree").clicked() {
                        app.select_working_tree();
                    }
                });
            });
        });
    }

    // Left sidebar
    if app.show_sidebar {
        let sidebar_max = (ui.available_width() * 0.65).max(320.0);
        let default_sb_w = app.settings.sidebar_width.clamp(150.0, sidebar_max);
        let resp = egui::Panel::left("sidebar")
            .default_size(default_sb_w)
            .min_size(150.0)
            .max_size(sidebar_max)
            .resizable(true)
            .show(ui, |ui| {
                sidebar::render(app, ui);
            });
        let actual_w = resp.response.rect.width();
        if actual_w >= 150.0 && (actual_w - app.settings.sidebar_width).abs() > 0.5 {
            app.settings.sidebar_width = actual_w;
            app.mark_layout_dirty();
        }
    }

    // Right Commit panel (summary + counter, description textarea & Commit action)
    if app.show_commit_panel {
        let right_max = (ui.available_width() * 0.48).max(280.0);
        let default_cp_w = app.settings.commit_panel_width.clamp(210.0, right_max);
        let resp = egui::Panel::right("commit_panel")
            .default_size(default_cp_w)
            .min_size(210.0)
            .max_size(right_max)
            .resizable(true)
            .show(ui, |ui| {
                commit_panel::render(app, ui);
            });
        let actual_w = resp.response.rect.width();
        if actual_w >= 210.0 && (actual_w - app.settings.commit_panel_width).abs() > 0.5 {
            app.settings.commit_panel_width = actual_w;
            app.mark_layout_dirty();
        }
    }

    // Search panel (bottom, toggled)
    if app.tabs[tab_idx].show_search {
        egui::Panel::bottom("search_panel_area")
            .default_size(210.0)
            .min_size(110.0)
            .resizable(true)
            .show(ui, |ui| {
                search_panel::render(app, ui);
            });
    }

    // Reorder panel (bottom, toggled)
    if app.tabs[tab_idx].reorder_state.active {
        egui::Panel::bottom("reorder_panel")
            .default_size(300.0)
            .min_size(150.0)
            .resizable(true)
            .show(ui, |ui| {
                reorder::render(app, ui);
            });
    }

    // Central area: commit graph/list (top) + optional draggable splitter + inspector/diff (bottom)
    egui::CentralPanel::default().show(ui, |ui| {
        if !app.show_top_panel {
            detail_view::render(app, ui);
            return;
        }
        if !app.show_bottom_panel {
            commit_list::render(app, ui);
            return;
        }

        let total_height = ui.available_height().max(260.0);
        let splitter_h = 6.0;
        let top_h = ((total_height - splitter_h) * app.graph_split_ratio)
            .clamp(120.0, (total_height - splitter_h - 120.0).max(120.0));
        let bottom_h = (total_height - splitter_h - top_h).max(100.0);

        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), top_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                commit_list::render(app, ui);
            },
        );

        // Draggable horizontal splitter
        let (split_rect, split_resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), splitter_h),
            egui::Sense::drag(),
        );
        if split_resp.hovered() || split_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let line_color = if split_resp.hovered() || split_resp.dragged() {
            egui::Color32::from_rgb(88, 166, 255)
        } else {
            ui.visuals().widgets.noninteractive.bg_stroke.color
        };
        ui.painter().hline(
            split_rect.x_range(),
            split_rect.center().y,
            egui::Stroke::new(
                if split_resp.hovered() || split_resp.dragged() {
                    2.0
                } else {
                    1.0
                },
                line_color,
            ),
        );
        if split_resp.dragged() {
            let delta = split_resp.drag_delta().y;
            let usable = (total_height - splitter_h).max(1.0);
            app.graph_split_ratio = (app.graph_split_ratio + delta / usable).clamp(0.2, 0.8);
            app.mark_layout_dirty();
        }

        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), bottom_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                detail_view::render(app, ui);
            },
        );
    });
}

/// Lay out a single-height horizontal row with right-aligned controls placed first
/// so left-aligned labels or inputs fit cleanly into the remaining width without
/// overlapping or expanding vertically inside `ScrollArea` containers.
pub fn right_left_row<R>(
    ui: &mut egui::Ui,
    min_height: f32,
    right: impl FnOnce(&mut egui::Ui),
    left: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let row_h = ui
        .text_style_height(&egui::TextStyle::Body)
        .max(ui.spacing().interact_size.y)
        .max(min_height);
    let total_w = (ui.available_width() - 2.0).max(1.0);
    ui.allocate_ui_with_layout(
        egui::vec2(total_w, row_h),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            right(ui);
            let rem_w = (ui.available_width() - ui.spacing().item_spacing.x.min(4.0)).max(1.0);
            ui.allocate_ui_with_layout(
                egui::vec2(rem_w, row_h),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_max_width(rem_w);
                    left(ui)
                },
            )
            .inner
        },
    )
    .inner
}

#[derive(Clone, Copy)]
enum PanelToggleSide {
    Left,
    Top,
    Bottom,
    Right,
}

fn panel_layout_toggle_button(
    ui: &mut egui::Ui,
    side: PanelToggleSide,
    active: bool,
    tooltip: &str,
) -> egui::Response {
    let size = egui::vec2(22.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        if hovered {
            ui.painter().rect_filled(
                rect,
                egui::CornerRadius::same(3),
                ui.visuals().widgets.hovered.bg_fill,
            );
        }

        let icon_rect = rect.shrink2(egui::vec2(3.5, 3.0));
        let stroke_color = if active || hovered {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        let fill_color = if active {
            egui::Color32::from_rgb(88, 166, 255)
        } else {
            egui::Color32::TRANSPARENT
        };

        let strip_rect = match side {
            PanelToggleSide::Left => egui::Rect::from_min_max(
                icon_rect.min,
                egui::pos2(icon_rect.min.x + 5.0, icon_rect.max.y),
            ),
            PanelToggleSide::Top => egui::Rect::from_min_max(
                icon_rect.min,
                egui::pos2(icon_rect.max.x, icon_rect.min.y + 4.5),
            ),
            PanelToggleSide::Bottom => egui::Rect::from_min_max(
                egui::pos2(icon_rect.min.x, icon_rect.max.y - 4.5),
                icon_rect.max,
            ),
            PanelToggleSide::Right => egui::Rect::from_min_max(
                egui::pos2(icon_rect.max.x - 5.0, icon_rect.min.y),
                icon_rect.max,
            ),
        };
        if active {
            ui.painter()
                .rect_filled(strip_rect, egui::CornerRadius::same(1), fill_color);
        } else {
            ui.painter().rect_stroke(
                strip_rect,
                egui::CornerRadius::same(1),
                egui::Stroke::new(0.8, stroke_color.gamma_multiply(0.55)),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().rect_stroke(
            icon_rect,
            egui::CornerRadius::same(2),
            egui::Stroke::new(1.1, stroke_color),
            egui::StrokeKind::Inside,
        );
    }
    resp.on_hover_text(tooltip)
}
