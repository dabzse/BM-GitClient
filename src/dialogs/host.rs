// BM::GitClient — GitHub & GitLab UI panels & dialogs (Accounts, PRs/MRs, Publish/Create Repo)
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::host::{
    Account, AccountManager, CreatePrRequest, CreateRepoRequest, HostKind, PrFilterState,
    PullRequestSummary, RemoteHostRepo, RemoteRepo,
};
use std::collections::BTreeMap;

/// Provider badge color for GitHub vs GitLab.
pub fn provider_color(kind: HostKind) -> egui::Color32 {
    match kind {
        HostKind::GitHub => egui::Color32::from_rgb(95, 165, 250),
        HostKind::GitLab => egui::Color32::from_rgb(245, 130, 65),
        HostKind::Bitbucket => egui::Color32::from_rgb(80, 140, 235),
        HostKind::Gitea => egui::Color32::from_rgb(100, 195, 115),
    }
}

/// UI state for the "Connect / Manage Hosting Accounts" form embedded in Settings -> Accounts.
pub struct HostAccountsPanelState {
    pub kind: HostKind,
    pub host_url: String,
    pub token: String,
    pub prefer_ssh: bool,
    pub sync_git_credentials: bool,
    pub busy: bool,
    pub status: Option<(String, bool)>,
}

impl Default for HostAccountsPanelState {
    fn default() -> Self {
        Self {
            kind: HostKind::GitHub,
            host_url: HostKind::GitHub.default_url().to_string(),
            token: String::new(),
            prefer_ssh: true,
            sync_git_credentials: true,
            busy: false,
            status: None,
        }
    }
}

pub enum AccountPanelAction {
    VerifyAndConnect {
        kind: HostKind,
        host_url: String,
        token: String,
        prefer_ssh: bool,
        sync_git_credentials: bool,
    },
    TestConnection(String),
    SetPrefs {
        account_id: String,
        prefer_ssh: bool,
        sync_git_credentials: bool,
    },
    Disconnect(String),
    OpenCloneBrowser(String),
}

pub fn render_accounts_manager_ui(
    ui: &mut egui::Ui,
    accounts: &AccountManager,
    state: &mut HostAccountsPanelState,
) -> Option<AccountPanelAction> {
    let mut action: Option<AccountPanelAction> = None;

    ui.heading("GitHub & GitLab Accounts");
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(
            "Connect GitHub or GitLab accounts with a Personal Access Token (PAT) to browse & clone \
             repositories, authenticate HTTPS remotes, upload SSH keys, and manage Pull/Merge Requests.",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);

    // Connected accounts
    if accounts.accounts().is_empty() {
        egui::Frame::default()
            .fill(ui.visuals().faint_bg_color)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .corner_radius(egui::CornerRadius::same(4))
            .show(ui, |ui| {
                ui.weak("No GitHub or GitLab accounts connected yet.");
            });
    } else {
        for acc in accounts.accounts() {
            let mut prefer_ssh = acc.prefer_ssh;
            let mut sync_creds = acc.sync_git_credentials;
            let frame = egui::Frame::default()
                .fill(ui.visuals().faint_bg_color)
                .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .corner_radius(egui::CornerRadius::same(5));
            frame.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(acc.kind.name())
                            .strong()
                            .size(11.5)
                            .color(provider_color(acc.kind)),
                    );
                    ui.label(egui::RichText::new(format!("@{}", acc.username)).strong());
                    if !acc.display_name.is_empty() && acc.display_name != acc.username {
                        ui.label(
                            egui::RichText::new(format!("({})", acc.display_name))
                                .small()
                                .weak(),
                        );
                    }
                    ui.label(egui::RichText::new(&acc.url).small().monospace().weak());
                });

                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    let prefs_changed = ui
                        .checkbox(&mut prefer_ssh, "Prefer SSH clone")
                        .on_hover_text("Default Clone URL to SSH when cloning from this account")
                        .changed()
                        | ui
                            .checkbox(&mut sync_creds, "Sync ~/.git-credentials")
                            .on_hover_text("Also store this token in ~/.git-credentials for Git CLI tools")
                            .changed();
                    if prefs_changed {
                        action = Some(AccountPanelAction::SetPrefs {
                            account_id: acc.id.clone(),
                            prefer_ssh,
                            sync_git_credentials: sync_creds,
                        });
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Disconnect").clicked() {
                            action = Some(AccountPanelAction::Disconnect(acc.id.clone()));
                        }
                        if ui
                            .add_enabled(!state.busy, egui::Button::new("Test").small())
                            .clicked()
                        {
                            action = Some(AccountPanelAction::TestConnection(acc.id.clone()));
                        }
                        if ui.small_button("Clone Repo…").clicked() {
                            action = Some(AccountPanelAction::OpenCloneBrowser(acc.id.clone()));
                        }
                        if (!acc.web_url.is_empty() || !acc.url.is_empty())
                            && ui.small_button("Profile ↗").clicked()
                        {
                            let profile_url = if !acc.web_url.trim().is_empty() {
                                acc.web_url.clone()
                            } else if acc.username.is_empty() {
                                acc.web_base_url()
                            } else {
                                format!("{}/{}", acc.web_base_url(), acc.username)
                            };
                            ui.ctx().open_url(egui::OpenUrl::new_tab(profile_url));
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
    }

    ui.add_space(8.0);
    ui.separator();
    ui.add_space(6.0);

    // Connect New Account Form
    ui.label(
        egui::RichText::new("Connect New Account")
            .strong()
            .size(13.0),
    );
    ui.add_space(4.0);

    egui::Grid::new("connect_host_account_grid")
        .num_columns(2)
        .spacing([10.0, 6.0])
        .show(ui, |ui| {
            ui.label("Provider:");
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(state.kind == HostKind::GitHub, "GitHub")
                    .clicked()
                {
                    if state.host_url.trim().is_empty()
                        || state.host_url == HostKind::GitLab.default_url()
                    {
                        state.host_url = HostKind::GitHub.default_url().to_string();
                    }
                    state.kind = HostKind::GitHub;
                }
                if ui
                    .selectable_label(state.kind == HostKind::GitLab, "GitLab")
                    .clicked()
                {
                    if state.host_url.trim().is_empty()
                        || state.host_url == HostKind::GitHub.default_url()
                    {
                        state.host_url = HostKind::GitLab.default_url().to_string();
                    }
                    state.kind = HostKind::GitLab;
                }
            });
            ui.end_row();

            ui.label("Host URL:");
            ui.add(
                egui::TextEdit::singleline(&mut state.host_url)
                    .desired_width(280.0)
                    .hint_text(state.kind.default_url()),
            );
            ui.end_row();

            ui.label("Access Token:");
            let token_resp = ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut state.token)
                        .password(true)
                        .desired_width(210.0)
                        .hint_text(match state.kind {
                            HostKind::GitHub => "ghp_... or github_pat_...",
                            HostKind::GitLab => "glpat-...",
                            _ => "Personal Access Token",
                        }),
                );
                if ui
                    .small_button("Create Token ↗")
                    .on_hover_text("Open browser to generate a Personal Access Token with required scopes")
                    .clicked()
                {
                    let url = state.kind.token_page_url(&state.host_url);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                r
            }).inner;
            if token_resp.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && !state.busy
                && !state.token.trim().is_empty()
            {
                action = Some(AccountPanelAction::VerifyAndConnect {
                    kind: state.kind,
                    host_url: state.host_url.clone(),
                    token: state.token.clone(),
                    prefer_ssh: state.prefer_ssh,
                    sync_git_credentials: state.sync_git_credentials,
                });
            }
            ui.end_row();
        });

    ui.add_space(3.0);
    let scope_hint = match state.kind {
        HostKind::GitLab => {
            "Recommended GitLab token scopes: api, read_repository, write_repository"
        }
        _ => "Recommended GitHub token scopes: repo, read:user, write:public_key",
    };
    ui.label(egui::RichText::new(scope_hint).small().weak());

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut state.prefer_ssh, "Prefer SSH when cloning");
        ui.checkbox(
            &mut state.sync_git_credentials,
            "Save token for Git HTTPS CLI (~/.git-credentials)",
        );
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let can_connect = !state.busy && !state.token.trim().is_empty();
        if ui
            .add_enabled(can_connect, egui::Button::new("Verify & Connect"))
            .clicked()
        {
            action = Some(AccountPanelAction::VerifyAndConnect {
                kind: state.kind,
                host_url: state.host_url.clone(),
                token: state.token.clone(),
                prefer_ssh: state.prefer_ssh,
                sync_git_credentials: state.sync_git_credentials,
            });
        }
        if state.busy {
            ui.spinner();
            ui.label("Verifying with host API…");
        }
    });

    if let Some((ref msg, is_err)) = state.status {
        ui.add_space(4.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(msg)
                    .size(11.5)
                    .color(if is_err {
                        egui::Color32::from_rgb(245, 110, 110)
                    } else {
                        egui::Color32::from_rgb(95, 205, 120)
                    }),
            )
            .wrap(),
        );
    }

    action
}

/// Cached repository lists per connected account for the Clone dialog browser.
#[derive(Default)]
pub struct HostRepoCache {
    pub selected_account_id: Option<String>,
    pub search: String,
    pub repos_by_account: BTreeMap<String, Vec<RemoteRepo>>,
    pub loading: bool,
    pub error: Option<String>,
}

// Pull Requests / Merge Requests Dialog

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HostPrTab {
    #[default]
    List,
    Create,
}

pub enum HostPrAction {
    Refresh {
        host_repo: RemoteHostRepo,
        filter: PrFilterState,
    },
    CheckoutPr {
        host_repo: RemoteHostRepo,
        pr: PullRequestSummary,
    },
    CreatePr {
        host_repo: RemoteHostRepo,
        req: CreatePrRequest,
    },
    OpenAccountsSettings,
}

pub struct HostPrDialog {
    pub open: bool,
    pub active_tab: HostPrTab,
    pub host_repo: Option<RemoteHostRepo>,
    pub filter: PrFilterState,
    pub search: String,
    pub prs: Vec<PullRequestSummary>,
    pub selected_number: Option<u64>,
    pub busy: bool,
    pub status: Option<(String, bool)>,
    // Create PR / MR form
    pub create_title: String,
    pub create_body: String,
    pub create_head: String,
    pub create_base: String,
    pub create_draft: bool,
}

impl Default for HostPrDialog {
    fn default() -> Self {
        Self {
            open: false,
            active_tab: HostPrTab::List,
            host_repo: None,
            filter: PrFilterState::Open,
            search: String::new(),
            prs: Vec::new(),
            selected_number: None,
            busy: false,
            status: None,
            create_title: String::new(),
            create_body: String::new(),
            create_head: String::new(),
            create_base: "main".to_string(),
            create_draft: false,
        }
    }
}

impl HostPrDialog {
    pub fn open_list(
        &mut self,
        host_repo: RemoteHostRepo,
        current_branch: Option<&str>,
        default_base: &str,
    ) {
        let same_repo = self
            .host_repo
            .as_ref()
            .is_some_and(|h| h.owner_repo == host_repo.owner_repo && h.host == host_repo.host);
        if !same_repo {
            self.prs.clear();
            self.selected_number = None;
        }
        self.host_repo = Some(host_repo);
        self.active_tab = HostPrTab::List;
        self.status = None;
        if let Some(br) = current_branch {
            self.create_head = br.to_string();
        }
        if !default_base.is_empty() {
            self.create_base = default_base.to_string();
        }
        self.open = true;
    }

    pub fn open_create(
        &mut self,
        host_repo: RemoteHostRepo,
        source_branch: String,
        target_branch: String,
    ) {
        self.host_repo = Some(host_repo);
        self.active_tab = HostPrTab::Create;
        self.create_head = source_branch.clone();
        self.create_base = target_branch;
        if self.create_title.trim().is_empty() {
            self.create_title = source_branch.replace(['-', '_'], " ");
        }
        self.status = None;
        self.open = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        accounts: &AccountManager,
    ) -> Option<HostPrAction> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }
        let Some(host_repo) = self.host_repo.clone() else {
            self.open = false;
            return None;
        };

        let term_plural = host_repo.kind.pr_term_plural();
        let term_singular = host_repo.kind.pr_term_singular();
        let matched_account = accounts.find_for_host(&host_repo.host);
        let mut action: Option<HostPrAction> = None;
        let mut still_open = self.open;

        egui::Window::new(format!(
            "{} — {} ({})",
            host_repo.kind.name(),
            term_plural,
            host_repo.owner_repo
        ))
        .open(&mut still_open)
        .collapsible(false)
        .resizable(true)
        .default_width(680.0)
        .default_height(460.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            // Header bar with account status & quick browser actions
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.active_tab, HostPrTab::List, term_plural);
                ui.selectable_value(
                    &mut self.active_tab,
                    HostPrTab::Create,
                    format!("Create {}", term_singular),
                );
                ui.separator();

                if let Some(acc) = matched_account {
                    ui.label(
                        egui::RichText::new(format!("Connected: @{}", acc.username))
                            .small()
                            .color(egui::Color32::from_rgb(95, 205, 120)),
                    );
                } else {
                    if ui.small_button(format!("Connect {} Account…", host_repo.kind.name())).clicked() {
                        action = Some(HostPrAction::OpenAccountsSettings);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Open in Browser ↗").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(host_repo.pulls_url()));
                    }
                });
            });
            ui.separator();

            match self.active_tab {
                HostPrTab::List => {
                    ui.horizontal_wrapped(|ui| {
                        let prev_filter = self.filter;
                        for f in [
                            PrFilterState::Open,
                            PrFilterState::Merged,
                            PrFilterState::Closed,
                            PrFilterState::All,
                        ] {
                            ui.selectable_value(&mut self.filter, f, f.label());
                        }
                        if self.filter != prev_filter {
                            action = Some(HostPrAction::Refresh {
                                host_repo: host_repo.clone(),
                                filter: self.filter,
                            });
                        }

                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .desired_width(170.0)
                                .hint_text("Filter by #number, title, author…"),
                        );

                        if ui
                            .add_enabled(!self.busy, egui::Button::new("↻ Refresh"))
                            .clicked()
                        {
                            action = Some(HostPrAction::Refresh {
                                host_repo: host_repo.clone(),
                                filter: self.filter,
                            });
                        }
                        if self.busy {
                            ui.spinner();
                        }
                    });

                    ui.add_space(4.0);
                    let q = self.search.trim().to_ascii_lowercase();
                    let filtered: Vec<PullRequestSummary> = self
                        .prs
                        .iter()
                        .filter(|p| {
                            if q.is_empty() {
                                return true;
                            }
                            let num_str = format!("#{}", p.number);
                            p.title.to_ascii_lowercase().contains(&q)
                                || p.author.to_ascii_lowercase().contains(&q)
                                || p.head_ref.to_ascii_lowercase().contains(&q)
                                || num_str.contains(&q)
                        })
                        .cloned()
                        .collect();

                    let list_h = (ui.available_height() - 125.0).max(130.0);
                    egui::ScrollArea::vertical()
                        .id_salt("host_pr_list_scroll")
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if filtered.is_empty() && !self.busy {
                                ui.add_space(12.0);
                                ui.weak(if self.prs.is_empty() {
                                    "No items loaded — click Refresh (or connect an account for private repos)."
                                } else {
                                    "No Pull/Merge Requests match the current filter."
                                });
                            }
                            for pr in &filtered {
                                let selected = self.selected_number == Some(pr.number);
                                let bg = if selected {
                                    egui::Color32::from_rgb(38, 56, 86)
                                } else {
                                    ui.visuals().faint_bg_color
                                };
                                let state_color = match pr.state.as_str() {
                                    "open" | "opened" => egui::Color32::from_rgb(80, 200, 120),
                                    "merged" => egui::Color32::from_rgb(175, 130, 245),
                                    _ => egui::Color32::from_rgb(225, 110, 110),
                                };
                                let resp = egui::Frame::default()
                                    .fill(bg)
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("#{}", pr.number))
                                                    .monospace()
                                                    .strong()
                                                    .color(state_color),
                                            );
                                            if pr.draft {
                                                ui.label(
                                                    egui::RichText::new("[Draft]")
                                                        .small()
                                                        .color(egui::Color32::from_rgb(180, 180, 195)),
                                                );
                                            }
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&pr.title).strong(),
                                                )
                                                .truncate(),
                                            );
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                egui::RichText::new(format!("@{}", pr.author))
                                                    .small()
                                                    .color(egui::Color32::from_rgb(135, 175, 230)),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "{} → {}",
                                                    pr.head_ref, pr.base_ref
                                                ))
                                                .small()
                                                .monospace()
                                                .weak(),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!("[{}]", pr.state))
                                                    .small()
                                                    .color(state_color),
                                            );
                                            if pr.updated_at.len() >= 10 {
                                                ui.label(
                                                    egui::RichText::new(&pr.updated_at[..10])
                                                        .small()
                                                        .weak(),
                                                );
                                            }
                                            if !pr.head_sha.is_empty() {
                                                let end = pr.head_sha.len().min(7);
                                                ui.label(
                                                    egui::RichText::new(&pr.head_sha[..end])
                                                        .small()
                                                        .monospace()
                                                        .weak(),
                                                );
                                            }
                                        });
                                    })
                                    .response
                                    .interact(egui::Sense::click());
                                if resp.clicked() {
                                    self.selected_number = Some(pr.number);
                                }
                                ui.add_space(3.0);
                            }
                        });

                    if let Some(sel) = self
                        .selected_number
                        .and_then(|n| self.prs.iter().find(|p| p.number == n))
                        .cloned()
                    {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .button(format!("Fetch & Checkout #{}", sel.number))
                                .on_hover_text("Fetch PR/MR head ref cleanly into a local branch and check it out")
                                .clicked()
                            {
                                action = Some(HostPrAction::CheckoutPr {
                                    host_repo: host_repo.clone(),
                                    pr: sel.clone(),
                                });
                            }
                            let item_url = if sel.web_url.trim().is_empty() {
                                host_repo.pr_item_url(sel.number)
                            } else {
                                sel.web_url.clone()
                            };
                            if ui.button("Open in Browser ↗").clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(item_url.clone()));
                            }
                            if ui.button("Copy URL").clicked() {
                                ctx.copy_text(item_url);
                                self.status = Some(("Copied URL to clipboard".to_string(), false));
                            }
                        });
                        if !sel.body.trim().is_empty() {
                            ui.add_space(3.0);
                            egui::ScrollArea::vertical()
                                .id_salt("host_pr_body_preview")
                                .max_height(70.0)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(sel.body.trim()).small().weak(),
                                        )
                                        .wrap(),
                                    );
                                });
                        }
                    }
                }
                HostPrTab::Create => {
                    egui::Grid::new("create_pr_grid")
                        .num_columns(2)
                        .spacing([10.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Title:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.create_title)
                                    .desired_width(420.0)
                                    .hint_text("Brief title for this Pull/Merge Request"),
                            );
                            ui.end_row();

                            ui.label("Source branch:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.create_head)
                                    .desired_width(240.0)
                                    .hint_text("feature/my-branch"),
                            );
                            ui.end_row();

                            ui.label("Target branch:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.create_base)
                                    .desired_width(240.0)
                                    .hint_text("main"),
                            );
                            ui.end_row();
                        });

                    ui.add_space(4.0);
                    ui.label("Description:");
                    ui.add(
                        egui::TextEdit::multiline(&mut self.create_body)
                            .desired_rows(5)
                            .desired_width(f32::INFINITY)
                            .hint_text("Describe your changes…"),
                    );
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.create_draft, "Create as Draft");

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        let has_account = matched_account.is_some();
                        let can_api = !self.busy
                            && has_account
                            && !self.create_title.trim().is_empty()
                            && !self.create_head.trim().is_empty()
                            && !self.create_base.trim().is_empty();
                        let create_btn = egui::Button::new(format!("Create {} via API", term_singular));
                        if ui
                            .add_enabled(can_api, create_btn)
                            .on_hover_text(if has_account {
                                "Submit directly using your connected account token (push branch first)"
                            } else {
                                "Connect an account in Settings -> Accounts first to create via API"
                            })
                            .clicked()
                        {
                            action = Some(HostPrAction::CreatePr {
                                host_repo: host_repo.clone(),
                                req: CreatePrRequest {
                                    title: self.create_title.clone(),
                                    body: self.create_body.clone(),
                                    head_branch: self.create_head.clone(),
                                    base_branch: self.create_base.clone(),
                                    draft: self.create_draft,
                                },
                            });
                        }

                        if ui.button(format!("Open New {} in Browser ↗", term_singular)).clicked() {
                            let url = host_repo.new_pr_url(
                                self.create_head.trim(),
                                Some(self.create_base.trim()),
                            );
                            ctx.open_url(egui::OpenUrl::new_tab(url));
                        }
                    });
                }
            }

            if let Some((ref msg, is_err)) = self.status {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(msg)
                            .size(11.5)
                            .color(if is_err {
                                egui::Color32::from_rgb(245, 110, 110)
                            } else {
                                egui::Color32::from_rgb(95, 205, 120)
                            }),
                    )
                    .wrap(),
                );
            }
        });

        self.open = still_open;
        action
    }
}

// Create / Publish Remote Repository Dialog

pub enum CreateRemoteRepoAction {
    Submit {
        account_id: String,
        req: CreateRepoRequest,
        remote_name: String,
        push_after_create: bool,
    },
    OpenAccountsSettings,
}

pub struct CreateRemoteRepoDialog {
    pub open: bool,
    pub selected_account_id: Option<String>,
    pub name: String,
    pub description: String,
    pub private: bool,
    pub remote_name: String,
    pub push_after_create: bool,
    pub for_active_repo: bool,
    pub busy: bool,
    pub error: Option<String>,
}

impl Default for CreateRemoteRepoDialog {
    fn default() -> Self {
        Self {
            open: false,
            selected_account_id: None,
            name: String::new(),
            description: String::new(),
            private: true,
            remote_name: "origin".to_string(),
            push_after_create: true,
            for_active_repo: false,
            busy: false,
            error: None,
        }
    }
}

impl CreateRemoteRepoDialog {
    pub fn open_new(&mut self, default_name: &str, for_active_repo: bool, account_id: Option<String>) {
        self.name = default_name.to_string();
        self.description.clear();
        self.private = true;
        self.remote_name = "origin".to_string();
        self.push_after_create = for_active_repo;
        self.for_active_repo = for_active_repo;
        if account_id.is_some() {
            self.selected_account_id = account_id;
        }
        self.error = None;
        self.busy = false;
        self.open = true;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        accounts: &AccountManager,
    ) -> Option<CreateRemoteRepoAction> {
        if !self.open {
            return None;
        }
        if !self.busy && super::close_on_escape(ctx) {
            self.open = false;
            return None;
        }

        let list = accounts.accounts();
        if self.selected_account_id.is_none()
            || !list.iter().any(|a| Some(&a.id) == self.selected_account_id.as_ref())
        {
            self.selected_account_id = list.first().map(|a| a.id.clone());
        }

        let mut action: Option<CreateRemoteRepoAction> = None;
        let mut still_open = self.open;
        let mut close_clicked = false;

        let title = if self.for_active_repo {
            "Publish Repository to GitHub / GitLab"
        } else {
            "Create Remote Repository"
        };

        egui::Window::new(title)
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                if list.is_empty() {
                    ui.label("No GitHub or GitLab accounts connected yet.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Connect Account…").clicked() {
                            action = Some(CreateRemoteRepoAction::OpenAccountsSettings);
                            close_clicked = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close_clicked = true;
                        }
                    });
                    return;
                }

                let selected_label = self
                    .selected_account_id
                    .as_deref()
                    .and_then(|id| accounts.find_by_id(id))
                    .map(Account::label)
                    .unwrap_or_else(|| "Select Account".to_string());

                egui::Grid::new("create_remote_repo_grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Account:");
                        egui::ComboBox::from_id_salt("create_repo_acct_combo")
                            .selected_text(selected_label)
                            .width(290.0)
                            .show_ui(ui, |ui| {
                                for acc in list {
                                    ui.selectable_value(
                                        &mut self.selected_account_id,
                                        Some(acc.id.clone()),
                                        acc.label(),
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Repository name:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.name)
                                .desired_width(290.0)
                                .hint_text("my-awesome-repo"),
                        );
                        ui.end_row();

                        ui.label("Description:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.description)
                                .desired_width(290.0)
                                .hint_text("Optional description"),
                        );
                        ui.end_row();

                        if self.for_active_repo {
                            ui.label("Remote name:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.remote_name)
                                    .desired_width(140.0)
                                    .hint_text("origin"),
                            );
                            ui.end_row();
                        }
                    });

                ui.add_space(4.0);
                ui.checkbox(&mut self.private, "Private repository");
                if self.for_active_repo {
                    ui.checkbox(
                        &mut self.push_after_create,
                        "Add remote and push current branch immediately",
                    );
                }

                if let Some(ref err) = self.error {
                    ui.add_space(4.0);
                    ui.colored_label(egui::Color32::from_rgb(245, 110, 110), err);
                }

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_submit = !self.busy
                        && self.selected_account_id.is_some()
                        && !self.name.trim().is_empty()
                        && (!self.for_active_repo || !self.remote_name.trim().is_empty());
                    let btn_lbl = if self.for_active_repo {
                        "Create & Publish"
                    } else {
                        "Create Repository"
                    };
                    if ui
                        .add_enabled(can_submit, egui::Button::new(btn_lbl))
                        .clicked()
                    {
                        if let Some(account_id) = self.selected_account_id.clone() {
                            action = Some(CreateRemoteRepoAction::Submit {
                                account_id,
                                req: CreateRepoRequest {
                                    name: self.name.trim().to_string(),
                                    description: self.description.trim().to_string(),
                                    private: self.private,
                                },
                                remote_name: self.remote_name.trim().to_string(),
                                push_after_create: self.for_active_repo && self.push_after_create,
                            });
                        }
                    }
                    if ui.button("Cancel").clicked() && !self.busy {
                        close_clicked = true;
                    }
                    if self.busy {
                        ui.spinner();
                        ui.label("Creating on host…");
                    }
                });
            });

        if (!still_open || close_clicked) && !self.busy {
            self.open = false;
            self.error = None;
        }
        action
    }
}
