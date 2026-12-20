// BM::GitClient — Clone dialog with native folder browser & GitHub/GitLab repository browser
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::host::{provider_color, HostRepoCache};
use crate::host::{Account, AccountManager, RemoteRepo};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CloneSourceTab {
    #[default]
    Url,
    Hosting,
}

pub enum CloneDialogAction {
    Clone {
        url: String,
        dest: String,
        bare: bool,
    },
    FetchRepos {
        account_id: String,
        search: String,
    },
    OpenAccountsSettings,
    OpenCreateRepo(Option<String>),
}

pub struct CloneDialog {
    pub open: bool,
    pub active_tab: CloneSourceTab,
    pub url: String,
    pub base_dir: String,
    pub path: String,
    pub bare: bool,
    pub error: Option<String>,
    pub selected_repo_full_name: Option<String>,
    pub protocol_override: Option<bool>,
}

impl Default for CloneDialog {
    fn default() -> Self {
        let home = dirs::home_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Self {
            open: false,
            active_tab: CloneSourceTab::Url,
            url: String::new(),
            base_dir: home.clone(),
            path: home,
            bare: false,
            error: None,
            selected_repo_full_name: None,
            protocol_override: None,
        }
    }
}

impl CloneDialog {
    pub fn open_for_account(&mut self, account_id: Option<String>, cache: &mut HostRepoCache) {
        self.error = None;
        self.active_tab = CloneSourceTab::Hosting;
        if let Some(id) = account_id {
            cache.selected_account_id = Some(id);
        }
        self.open = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        busy: bool,
        accounts: &AccountManager,
        cache: &mut HostRepoCache,
    ) -> Option<CloneDialogAction> {
        if !self.open {
            return None;
        }
        if !busy && super::close_on_escape(ctx) {
            self.open = false;
            self.error = None;
            return None;
        }

        let mut action: Option<CloneDialogAction> = None;
        let mut still_open = self.open;
        let mut close_clicked = false;
        let default_w = if self.active_tab == CloneSourceTab::Hosting {
            620.0
        } else {
            480.0
        };

        egui::Window::new("Clone Repository")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(default_w)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.active_tab,
                        CloneSourceTab::Url,
                        "Repository URL",
                    );
                    let host_lbl = if accounts.accounts().is_empty() {
                        "GitHub / GitLab".to_string()
                    } else {
                        format!("GitHub / GitLab ({})", accounts.accounts().len())
                    };
                    ui.selectable_value(&mut self.active_tab, CloneSourceTab::Hosting, host_lbl);
                });
                ui.separator();
                ui.add_space(4.0);

                if self.active_tab == CloneSourceTab::Hosting {
                    if let Some(host_act) = self.render_hosting_browser(ui, busy, accounts, cache) {
                        action = Some(host_act);
                    }
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                }

                ui.label("Repository URL:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.url)
                        .desired_width(f32::INFINITY)
                        .hint_text("https://... or git@..."),
                );
                ui.add_space(6.0);

                ui.label("Destination directory:");
                ui.horizontal(|ui| {
                    let path_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.path)
                            .desired_width(ui.available_width() - 82.0),
                    );
                    if path_resp.changed() {
                        self.base_dir = self.path.clone();
                    }
                    if ui.button("Browse…").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let base = folder.display().to_string();
                            self.base_dir = base.clone();
                            self.path = if let Some(repo_name) = self
                                .selected_repo_full_name
                                .as_deref()
                                .and_then(|f| f.rsplit('/').next())
                            {
                                folder.join(repo_name).display().to_string()
                            } else {
                                base
                            };
                        }
                    }
                });
                ui.add_space(4.0);
                ui.checkbox(&mut self.bare, "Bare repository");
                ui.add_space(6.0);

                if let Some(ref err) = self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err.as_str());
                }

                ui.horizontal(|ui| {
                    let can_clone =
                        !busy && !self.url.trim().is_empty() && !self.path.trim().is_empty();
                    if ui.add_enabled(can_clone, egui::Button::new("Clone")).clicked() {
                        action = Some(CloneDialogAction::Clone {
                            url: self.url.trim().to_string(),
                            dest: self.path.trim().to_string(),
                            bare: self.bare,
                        });
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                    if busy {
                        ui.spinner();
                        ui.label("Cloning…");
                    }
                });
            });

        if (!still_open || close_clicked) && !busy {
            self.open = false;
            self.error = None;
        }
        action
    }

    fn render_hosting_browser(
        &mut self,
        ui: &mut egui::Ui,
        busy: bool,
        accounts: &AccountManager,
        cache: &mut HostRepoCache,
    ) -> Option<CloneDialogAction> {
        let acct_list = accounts.accounts();
        if acct_list.is_empty() {
            let mut open_accts = false;
            egui::Frame::default()
                .fill(ui.visuals().faint_bg_color)
                .inner_margin(egui::Margin::symmetric(10, 10))
                .corner_radius(egui::CornerRadius::same(4))
                .show(ui, |ui| {
                    ui.label("Connect a GitHub or GitLab account to browse and clone your repositories directly.");
                    ui.add_space(6.0);
                    if ui.button("Connect GitHub / GitLab Account…").clicked() {
                        open_accts = true;
                    }
                });
            return open_accts.then_some(CloneDialogAction::OpenAccountsSettings);
        }

        if cache.selected_account_id.is_none()
            || !acct_list
                .iter()
                .any(|a| Some(&a.id) == cache.selected_account_id.as_ref())
        {
            cache.selected_account_id = acct_list.first().map(|a| a.id.clone());
        }

        let mut action: Option<CloneDialogAction> = None;
        let selected_acct = cache
            .selected_account_id
            .as_deref()
            .and_then(|id| accounts.find_by_id(id));

        let mut trigger_fetch = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Account:");
            let sel_lbl = selected_acct
                .map(Account::label)
                .unwrap_or_else(|| "Select Account".to_string());
            let prev_id = cache.selected_account_id.clone();
            egui::ComboBox::from_id_salt("clone_host_acct_combo")
                .selected_text(sel_lbl)
                .width(240.0)
                .show_ui(ui, |ui| {
                    for acc in acct_list {
                        ui.selectable_value(
                            &mut cache.selected_account_id,
                            Some(acc.id.clone()),
                            acc.label(),
                        );
                    }
                });
            if cache.selected_account_id != prev_id {
                self.protocol_override = None;
                trigger_fetch = true;
            }

            if ui
                .add_enabled(!cache.loading, egui::Button::new("↻ Refresh"))
                .clicked()
            {
                trigger_fetch = true;
            }
            if ui.small_button("＋ New Repo…").clicked() {
                action = Some(CloneDialogAction::OpenCreateRepo(
                    cache.selected_account_id.clone(),
                ));
            }
            if ui.small_button("Accounts…").clicked() {
                action = Some(CloneDialogAction::OpenAccountsSettings);
            }
        });

        let selected_acct = cache
            .selected_account_id
            .as_deref()
            .and_then(|id| accounts.find_by_id(id));
        let acct_prefer_ssh = selected_acct.map(|a| a.prefer_ssh).unwrap_or(true);
        let use_ssh = self.protocol_override.unwrap_or(acct_prefer_ssh);

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let search_resp = ui.add(
                egui::TextEdit::singleline(&mut cache.search)
                    .desired_width(ui.available_width() - 180.0)
                    .hint_text("Filter repositories by name or description…"),
            );
            if search_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_fetch = true;
            }
            ui.label("Protocol:");
            let mut proto_changed = false;
            if ui.selectable_label(use_ssh, "SSH").clicked() && !use_ssh {
                self.protocol_override = Some(true);
                proto_changed = true;
            }
            if ui.selectable_label(!use_ssh, "HTTPS").clicked() && use_ssh {
                self.protocol_override = Some(false);
                proto_changed = true;
            }
            if proto_changed {
                if let (Some(acct_id), Some(sel_full)) = (
                    cache.selected_account_id.as_deref(),
                    self.selected_repo_full_name.as_deref(),
                ) {
                    if let Some(repo) = cache
                        .repos_by_account
                        .get(acct_id)
                        .and_then(|list| list.iter().find(|r| r.full_name == sel_full))
                    {
                        let next_ssh = self.protocol_override.unwrap_or(acct_prefer_ssh);
                        self.url = repo.preferred_clone_url(next_ssh).to_string();
                    }
                }
            }
        });

        // Auto-load repos the first time an account is viewed here
        if let Some(ref acct_id) = cache.selected_account_id {
            if !cache.repos_by_account.contains_key(acct_id)
                && !cache.loading
                && cache.error.is_none()
            {
                trigger_fetch = true;
            }
            if trigger_fetch && !cache.loading && action.is_none() {
                action = Some(CloneDialogAction::FetchRepos {
                    account_id: acct_id.clone(),
                    search: cache.search.clone(),
                });
            }
        }

        if cache.loading {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading repositories…");
            });
        }
        if let Some(ref err) = cache.error {
            ui.add_space(4.0);
            ui.colored_label(egui::Color32::from_rgb(245, 110, 110), err);
        }

        ui.add_space(4.0);
        let q = cache.search.trim().to_ascii_lowercase();
        let repos: Vec<RemoteRepo> = cache
            .selected_account_id
            .as_deref()
            .and_then(|id| cache.repos_by_account.get(id))
            .map(|list| {
                list.iter()
                    .filter(|r| {
                        if q.is_empty() {
                            return true;
                        }
                        r.full_name.to_ascii_lowercase().contains(&q)
                            || r.description.to_ascii_lowercase().contains(&q)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        let acct_color = selected_acct
            .map(|a| provider_color(a.kind))
            .unwrap_or_else(|| egui::Color32::from_rgb(130, 175, 240));

        egui::ScrollArea::vertical()
            .id_salt("clone_host_repos_scroll")
            .max_height(210.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if repos.is_empty() && !cache.loading {
                    ui.weak("No matching repositories found.");
                }
                for repo in &repos {
                    let is_sel =
                        self.selected_repo_full_name.as_deref() == Some(repo.full_name.as_str());
                    let bg = if is_sel {
                        egui::Color32::from_rgb(38, 56, 86)
                    } else {
                        ui.visuals().faint_bg_color
                    };
                    let resp = egui::Frame::default()
                        .fill(bg)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .corner_radius(egui::CornerRadius::same(4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&repo.full_name)
                                            .strong()
                                            .color(acct_color),
                                    )
                                    .truncate(),
                                );
                                let vis_color = if repo.is_private {
                                    egui::Color32::from_rgb(235, 175, 80)
                                } else {
                                    egui::Color32::from_rgb(95, 200, 120)
                                };
                                ui.label(
                                    egui::RichText::new(format!("[{}]", repo.visibility))
                                        .small()
                                        .color(vis_color),
                                );
                                if repo.is_fork {
                                    ui.label(egui::RichText::new("[fork]").small().weak());
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if !repo.web_url.is_empty()
                                            && ui
                                                .small_button("↗")
                                                .on_hover_text("Open repository in browser")
                                                .clicked()
                                        {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(
                                                repo.web_url.clone(),
                                            ));
                                        }
                                        if repo.updated_at.len() >= 10 {
                                            ui.label(
                                                egui::RichText::new(&repo.updated_at[..10])
                                                    .small()
                                                    .weak(),
                                            );
                                        }
                                        ui.label(
                                            egui::RichText::new(&repo.default_branch)
                                                .small()
                                                .monospace()
                                                .weak(),
                                        );
                                        if repo.stars > 0 {
                                            ui.label(
                                                egui::RichText::new(format!("★ {}", repo.stars))
                                                    .small()
                                                    .color(egui::Color32::from_rgb(240, 195, 85)),
                                            );
                                        }
                                    },
                                );
                            });
                            if !repo.description.trim().is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(repo.description.trim()).small().weak(),
                                    )
                                    .truncate(),
                                );
                            }
                        })
                        .response
                        .interact(egui::Sense::click());

                    if resp.clicked() || resp.double_clicked() {
                        self.selected_repo_full_name = Some(repo.full_name.clone());
                        self.url = repo.preferred_clone_url(use_ssh).to_string();
                        if !self.base_dir.trim().is_empty() {
                            let dest = PathBuf::from(self.base_dir.trim()).join(&repo.name);
                            self.path = dest.display().to_string();
                        }
                        if resp.double_clicked() && !busy && !self.url.is_empty() && !self.path.is_empty() {
                            action = Some(CloneDialogAction::Clone {
                                url: self.url.clone(),
                                dest: self.path.clone(),
                                bare: self.bare,
                            });
                        }
                    }
                    ui.add_space(3.0);
                }
            });

        action
    }
}
