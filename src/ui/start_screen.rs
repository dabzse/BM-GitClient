// BM::GitClient — Start / Launcher screen (repos, recent history, workspaces)
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::window_chrome;
use crate::app::GitClientApp;
use crate::conf::settings::WindowButtonPosition;
use crate::{APP_NAME, APP_VERSION};

pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    // Only draw the dedicated start-screen titlebar when no tabs are open yet;
    // when tabs exist, toolbar::render() already renders window chrome at the top.
    let win_controls = app.settings.window_controls;
    if app.tabs.is_empty() && win_controls != WindowButtonPosition::System {
        egui::Panel::top("start_titlebar").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(24.0);
                if win_controls == WindowButtonPosition::Left {
                    ui.add_space(6.0);
                    window_chrome::render_window_controls(ui, WindowButtonPosition::Left);
                    ui.add_space(6.0);
                }
                let title_resp = ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("{} v{}", APP_NAME, APP_VERSION))
                            .size(12.0)
                            .color(egui::Color32::from_rgb(145, 152, 168)),
                    )
                    .sense(egui::Sense::click_and_drag()),
                );
                window_chrome::handle_titlebar_drag(ui, &title_resp);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if win_controls == WindowButtonPosition::Right {
                        ui.add_space(6.0);
                        window_chrome::render_window_controls(ui, WindowButtonPosition::Right);
                        ui.add_space(6.0);
                    }
                    let avail = ui.available_size();
                    if avail.x > 4.0 {
                        let (_, drag_resp) = ui.allocate_exact_size(
                            egui::vec2(avail.x, 24.0),
                            egui::Sense::click_and_drag(),
                        );
                        window_chrome::handle_titlebar_drag(ui, &drag_resp);
                    }
                });
            });
        });
    }

    egui::CentralPanel::default().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(32.0);

                if !app.tabs.is_empty() {
                    if ui
                        .button(format!("← Back to Open Tabs ({})", app.tabs.len()))
                        .clicked()
                    {
                        app.back_to_tabs();
                    }
                    ui.add_space(12.0);
                }

                ui.heading(
                    egui::RichText::new(APP_NAME)
                        .size(34.0)
                        .strong()
                        .color(egui::Color32::from_rgb(88, 166, 255)),
                );
                ui.label(
                    egui::RichText::new(format!("v{}", APP_VERSION))
                        .size(13.0)
                        .color(egui::Color32::from_rgb(130, 138, 155)),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Fast, simple Git client in Rust")
                        .size(15.0)
                        .color(egui::Color32::from_rgb(165, 172, 188)),
                );

                ui.add_space(24.0);
                ui.separator();
                ui.add_space(16.0);

                // Open repository input + native folder browser
                ui.label(egui::RichText::new("Open Repository").size(17.0).strong());
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let row_w = (ui.available_width() * 0.66).clamp(360.0, 660.0);
                    let pad = ((ui.available_width() - row_w) * 0.5).max(0.0);
                    ui.add_space(pad);
                    let response = ui.add_sized(
                        [row_w - 155.0, 28.0],
                        egui::TextEdit::singleline(&mut app.open_path)
                            .hint_text("Enter repository path...")
                            .font(egui::TextStyle::Body),
                    );
                    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let path = app.open_path.clone();
                        app.open_repo(&path);
                    }
                    if ui.button("Browse…").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let path_str = folder.display().to_string();
                            app.open_path = path_str.clone();
                            app.open_repo(&path_str);
                        }
                    }
                    if ui.button("Open").clicked() && !app.open_path.trim().is_empty() {
                        let path = app.open_path.clone();
                        app.open_repo(&path);
                    }
                });

                ui.add_space(14.0);

                // Clone / Init / Accounts / Settings buttons
                ui.horizontal(|ui| {
                    let btn_row_w = if app.tabs.is_empty() { 540.0 } else { 440.0 };
                    let pad = ((ui.available_width() - btn_row_w) * 0.5).max(0.0);
                    ui.add_space(pad);
                    if ui
                        .button(egui::RichText::new("Clone Repository…").size(14.0))
                        .clicked()
                    {
                        app.clone_dialog.error = None;
                        app.clone_dialog.open = true;
                    }
                    ui.add_space(8.0);
                    if ui
                        .button(egui::RichText::new("Init New Repository…").size(14.0))
                        .clicked()
                    {
                        app.show_init_dialog = true;
                        app.init_path = app.open_path.clone();
                    }
                    ui.add_space(8.0);
                    let acct_lbl = if app.accounts.accounts().is_empty() {
                        "GitHub / GitLab…".to_string()
                    } else {
                        format!("Accounts ({})…", app.accounts.accounts().len())
                    };
                    if ui
                        .button(egui::RichText::new(acct_lbl).size(14.0))
                        .clicked()
                    {
                        app.open_accounts_settings();
                    }
                    if app.tabs.is_empty() {
                        ui.add_space(8.0);
                        if ui.button(egui::RichText::new("Settings…").size(14.0)).clicked() {
                            let repo_path = app
                                .active_tab()
                                .map(|t| std::path::PathBuf::from(&t.path));
                            app.settings_dialog
                                .open_with(app.settings.clone(), repo_path.as_deref());
                        }
                    }
                });

                if !app.accounts.accounts().is_empty() {
                    ui.add_space(8.0);
                    if ui
                        .link(
                            egui::RichText::new("Browse & Clone from Connected GitHub / GitLab Accounts →")
                                .size(13.0),
                        )
                        .clicked()
                    {
                        app.clone_dialog
                            .open_for_account(None, &mut app.host_repo_cache);
                    }
                }

                // Current directory quick open
                if let Ok(cwd) = std::env::current_dir() {
                    if cwd.join(".git").exists() || git2::Repository::discover(&cwd).is_ok() {
                        ui.add_space(20.0);
                        ui.label(
                            egui::RichText::new("Current Directory")
                                .size(13.0)
                                .color(egui::Color32::from_rgb(140, 145, 160)),
                        );
                        let label = cwd.display().to_string();
                        if ui.link(egui::RichText::new(&label).size(13.0)).clicked() {
                            app.open_repo(&label);
                        }
                    }
                }

                // Workspaces section
                ui.add_space(22.0);
                ui.horizontal(|ui| {
                    let box_w = (ui.available_width() * 0.66).clamp(360.0, 660.0);
                    let pad = ((ui.available_width() - box_w) * 0.5).max(0.0);
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(box_w);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Workspaces").size(14.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Manage / New…").clicked() {
                                    app.workspace_dialog.open_for(
                                        app.settings.active_workspace.as_deref(),
                                        &app.workspaces,
                                    );
                                }
                            });
                        });
                        ui.add_space(4.0);

                        if app.workspaces.workspaces().is_empty() {
                            ui.weak("No workspaces yet — create one to group multi-repo projects and open them together.");
                        } else {
                            let ws_entries: Vec<(String, usize, Option<String>)> = app
                                .workspaces
                                .workspaces()
                                .iter()
                                .map(|w| {
                                    (
                                        w.name.clone(),
                                        w.repo_paths.len(),
                                        w.repo_paths.first().cloned(),
                                    )
                                })
                                .collect();
                            let mut open_ws: Option<String> = None;
                            for (name, count, first_path) in ws_entries {
                                let frame = egui::Frame::default()
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .corner_radius(egui::CornerRadius::same(4));
                                frame.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .link(egui::RichText::new(&name).strong().size(13.0))
                                            .clicked()
                                        {
                                            open_ws = Some(name.clone());
                                        }
                                        ui.label(
                                            egui::RichText::new(format!("({} repos)", count))
                                                .size(11.5)
                                                .color(egui::Color32::from_rgb(135, 145, 165)),
                                        );
                                        if let Some(first) = first_path {
                                            ui.label(
                                                egui::RichText::new(first)
                                                    .size(11.0)
                                                    .color(egui::Color32::from_rgb(120, 126, 140)),
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("Open Workspace").clicked() {
                                                    open_ws = Some(name.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(3.0);
                            }
                            if let Some(name) = open_ws {
                                app.open_workspace(&name);
                            }
                        }
                    });
                });

                // Recent Repositories
                if app.recent_repos.count() > 0 {
                    ui.add_space(22.0);
                    ui.horizontal(|ui| {
                        let box_w = (ui.available_width() * 0.66).clamp(360.0, 660.0);
                        let pad = ((ui.available_width() - box_w) * 0.5).max(0.0);
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            ui.set_width(box_w);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Recent Repositories").size(14.0).strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Clear").clicked() {
                                            app.recent_repos.clear();
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);

                            let entries: Vec<(usize, String, String)> = app
                                .recent_repos
                                .entries()
                                .iter()
                                .enumerate()
                                .map(|(i, r)| (i, r.display_name.clone(), r.path.clone()))
                                .collect();

                            let mut to_open: Option<String> = None;
                            let mut to_remove: Option<usize> = None;

                            for (idx, name, path) in entries {
                                let frame = egui::Frame::default()
                                    .fill(ui.visuals().faint_bg_color)
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .corner_radius(egui::CornerRadius::same(4));
                                frame.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if ui
                                            .link(egui::RichText::new(&name).strong().size(13.0))
                                            .clicked()
                                        {
                                            to_open = Some(path.clone());
                                        }
                                        ui.label(
                                            egui::RichText::new(&path)
                                                .size(11.0)
                                                .color(egui::Color32::from_rgb(130, 136, 150)),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("✕").clicked() {
                                                    to_remove = Some(idx);
                                                }
                                            },
                                        );
                                    });
                                });
                                ui.add_space(3.0);
                            }

                            if let Some(p) = to_open {
                                app.open_repo(&p);
                            } else if let Some(idx) = to_remove {
                                app.recent_repos.remove(idx);
                            }
                        });
                    });
                }

                ui.add_space(28.0);
            });
        });
    });
}
