// BM::GitClient — Workspace management dialog
//
// Lets users create, rename, edit, and open named Workspaces (repo groups).
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::conf::workspaces::WorkspaceStore;
use std::path::PathBuf;

/// Action emitted by [`WorkspaceDialog`] to be handled by the app controller.
#[derive(Debug, Clone)]
pub enum WorkspaceDialogAction {
    OpenWorkspace(String),
    CreateEmpty(String),
    SaveFromOpenTabs(String),
    Rename { old_name: String, new_name: String },
    Delete(String),
    AddRepo { workspace: String, path: String },
    RemoveRepo { workspace: String, path: String },
    OpenSingleRepo(String),
    ExportWorkspaces(PathBuf),
    ImportWorkspaces(PathBuf),
}

/// Modal window for managing named workspaces and their repository lists.
pub struct WorkspaceDialog {
    pub open: bool,
    pub selected: Option<String>,
    pub new_name: String,
    pub rename_buf: String,
}

impl Default for WorkspaceDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceDialog {
    pub fn new() -> Self {
        Self {
            open: false,
            selected: None,
            new_name: String::new(),
            rename_buf: String::new(),
        }
    }

    pub fn open_for(&mut self, active_workspace: Option<&str>, store: &WorkspaceStore) {
        self.open = true;
        self.selected = active_workspace
            .filter(|name| store.find(name).is_some())
            .map(str::to_string)
            .or_else(|| store.workspaces().first().map(|w| w.name.clone()));
        self.rename_buf = self.selected.clone().unwrap_or_default();
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        store: &WorkspaceStore,
        open_tab_paths: &[String],
        recent_items: &[(String, String)],
    ) -> Option<WorkspaceDialogAction> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }

        // Keep selection valid after deletions/renames.
        if let Some(sel) = &self.selected {
            if store.find(sel).is_none() {
                self.selected = store.workspaces().first().map(|w| w.name.clone());
                self.rename_buf = self.selected.clone().unwrap_or_default();
            }
        } else if let Some(first) = store.workspaces().first() {
            self.selected = Some(first.name.clone());
            self.rename_buf = first.name.clone();
        }

        let mut action: Option<WorkspaceDialogAction> = None;
        let mut still_open = self.open;
        let mut close_clicked = false;

        egui::Window::new("Workspaces")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([700.0, 440.0])
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(
                        "Group related repositories into Workspaces and open all their tabs in one click.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);

                // Create bar
                ui.horizontal(|ui| {
                    ui.label("New workspace:");
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.new_name)
                            .hint_text("e.g. Microservices, Frontend, OSS…")
                            .desired_width(220.0),
                    );
                    let valid_name = !self.new_name.trim().is_empty();
                    let enter_pressed =
                        edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    ui.add_enabled_ui(valid_name && !open_tab_paths.is_empty(), |ui| {
                        if ui
                            .button(format!("Save Open Tabs ({})", open_tab_paths.len()))
                            .clicked()
                            || (enter_pressed && !open_tab_paths.is_empty())
                        {
                            let name = self.new_name.trim().to_string();
                            self.selected = Some(name.clone());
                            self.rename_buf = name.clone();
                            self.new_name.clear();
                            action = Some(WorkspaceDialogAction::SaveFromOpenTabs(name));
                        }
                    });

                    ui.add_enabled_ui(valid_name, |ui| {
                        if ui.button("Create Empty").clicked()
                            || (enter_pressed && open_tab_paths.is_empty())
                        {
                            let name = self.new_name.trim().to_string();
                            self.selected = Some(name.clone());
                            self.rename_buf = name.clone();
                            self.new_name.clear();
                            action = Some(WorkspaceDialogAction::CreateEmpty(name));
                        }
                    });
                });

                ui.separator();

                // Split view: left list of workspaces, right selected workspace details
                ui.columns(2, |cols| {
                    cols[0].heading("Saved Workspaces");
                    cols[0].add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("ws_list_scroll")
                        .max_height(280.0)
                        .show(&mut cols[0], |ui| {
                            if store.workspaces().is_empty() {
                                ui.weak("No workspaces yet. Create one above.");
                            }
                            for ws in store.workspaces() {
                                let selected = self.selected.as_deref() == Some(ws.name.as_str());
                                let label = format!("{}  ({} repos)", ws.name, ws.repo_paths.len());
                                if ui.selectable_label(selected, label).clicked() {
                                    self.selected = Some(ws.name.clone());
                                    self.rename_buf = ws.name.clone();
                                }
                            }
                        });

                    if let Some(sel_name) = self.selected.clone() {
                        if let Some(ws) = store.find(&sel_name) {
                            cols[1].horizontal(|ui| {
                                ui.heading(&ws.name);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Delete").clicked() {
                                            action =
                                                Some(WorkspaceDialogAction::Delete(ws.name.clone()));
                                        }
                                        if !ws.repo_paths.is_empty()
                                            && ui.button("Open All in Tabs").clicked()
                                        {
                                            action = Some(WorkspaceDialogAction::OpenWorkspace(
                                                ws.name.clone(),
                                            ));
                                            close_clicked = true;
                                        }
                                    },
                                );
                            });

                            cols[1].horizontal(|ui| {
                                ui.label("Name:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.rename_buf)
                                        .desired_width(160.0),
                                );
                                let changed = !self.rename_buf.trim().is_empty()
                                    && self.rename_buf.trim() != ws.name;
                                ui.add_enabled_ui(changed, |ui| {
                                    if ui.button("Rename").clicked() {
                                        let new_name = self.rename_buf.trim().to_string();
                                        self.selected = Some(new_name.clone());
                                        action = Some(WorkspaceDialogAction::Rename {
                                            old_name: ws.name.clone(),
                                            new_name,
                                        });
                                    }
                                });
                            });

                            cols[1].add_space(4.0);
                            cols[1].horizontal(|ui| {
                                ui.strong("Repositories");
                                if ui.small_button("+ Add Folder…").clicked() {
                                    if let Some(folder) = rfd::FileDialog::new()
                                        .set_title("Add Repository to Workspace")
                                        .pick_folder()
                                    {
                                        action = Some(WorkspaceDialogAction::AddRepo {
                                            workspace: ws.name.clone(),
                                            path: folder.to_string_lossy().into_owned(),
                                        });
                                    }
                                }
                                if !open_tab_paths.is_empty() {
                                    ui.menu_button("+ From Open Tabs", |ui| {
                                        for p in open_tab_paths {
                                            if ui.button(p).clicked() {
                                                action = Some(WorkspaceDialogAction::AddRepo {
                                                    workspace: ws.name.clone(),
                                                    path: p.clone(),
                                                });
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                                if !recent_items.is_empty() {
                                    ui.menu_button("+ Recent", |ui| {
                                        for (name, path) in recent_items {
                                            if ui.button(format!("{name} ({path})")).clicked() {
                                                action = Some(WorkspaceDialogAction::AddRepo {
                                                    workspace: ws.name.clone(),
                                                    path: path.clone(),
                                                });
                                                ui.close();
                                            }
                                        }
                                    });
                                }
                            });

                            cols[1].add_space(4.0);
                            egui::ScrollArea::vertical()
                                .id_salt("ws_repos_scroll")
                                .max_height(215.0)
                                .show(&mut cols[1], |ui| {
                                    if ws.repo_paths.is_empty() {
                                        ui.weak("Empty workspace — add folders above.");
                                    }
                                    for path in &ws.repo_paths {
                                        ui.horizontal(|ui| {
                                            let exists = std::path::Path::new(path).exists();
                                            let name = std::path::Path::new(path)
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or(path.as_str());
                                            let btn = ui.button(if exists {
                                                format!("Open {name}")
                                            } else {
                                                format!("Missing: {name}")
                                            });
                                            if btn.on_hover_text(path).clicked() && exists {
                                                action = Some(
                                                    WorkspaceDialogAction::OpenSingleRepo(
                                                        path.clone(),
                                                    ),
                                                );
                                                close_clicked = true;
                                            }
                                            ui.label(egui::RichText::new(path).small().weak());
                                            if ui
                                                .small_button("✕")
                                                .on_hover_text("Remove from workspace")
                                                .clicked()
                                            {
                                                action = Some(WorkspaceDialogAction::RemoveRepo {
                                                    workspace: ws.name.clone(),
                                                    path: path.clone(),
                                                });
                                            }
                                        });
                                    }
                                });
                        }
                    } else {
                        cols[1].weak("Select or create a workspace.");
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Export Workspaces…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("bm-git-workspaces.json")
                            .save_file()
                        {
                            action = Some(WorkspaceDialogAction::ExportWorkspaces(path));
                        }
                    }
                    if ui.button("Import / Merge…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .pick_file()
                        {
                            action = Some(WorkspaceDialogAction::ImportWorkspaces(path));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            });

        self.open = still_open && !close_clicked;
        action
    }
}
