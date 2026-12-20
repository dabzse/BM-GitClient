// BM::GitClient — Application state, theme, and wired git actions
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::activity_log::{ActivityLog, LogEntry};
use crate::conf::fonts;
use crate::conf::recent::RecentRepositories;
use crate::conf::settings::{FileViewMode, Settings};
use crate::conf::workspaces::WorkspaceStore;
use crate::cred::store::CredentialStore;
use crate::dialogs::about::AboutDialog;
use crate::dialogs::auth::{AuthDialog, PendingAuthRetry, SubmittedAuth};
use crate::dialogs::branch::{DeleteBranchDialog, NewBranchDialog, RenameBranchDialog};
use crate::dialogs::clone::{CloneDialog, CloneDialogAction};
use crate::dialogs::commit::{CommitDialog, CommitDraft};
use crate::dialogs::confirm::{ConfirmDialog, PendingConfirmAction};
use crate::dialogs::file_history::FileHistoryDialog;
use crate::dialogs::host::{
    AccountPanelAction, CreateRemoteRepoAction, CreateRemoteRepoDialog, HostPrAction,
    HostPrDialog, HostRepoCache,
};
use crate::dialogs::merge::MergeDialog;
use crate::dialogs::onboarding::{OnboardingAction, OnboardingStep, RepoOnboardingDialog};
use crate::dialogs::remote::RemoteDialog;
use crate::dialogs::settings::SettingsDialog;
use crate::dialogs::ssh_key::{SshKeyDialog, UploadSshKeyRequest};
use crate::dialogs::stash::StashDialog;
use crate::dialogs::tag::TagDialog;
use crate::dialogs::workspace::{WorkspaceDialog, WorkspaceDialogAction};
use crate::git::patch::Hunk;
use crate::git::repository::{ConflictSide, MergeOutcome};
use crate::git::Repository;
use crate::host::{
    self, Account, AccountManager, HostApiContext, HostApiOutcome, RemoteHostRepo,
};
use crate::repo_state::{
    AsyncTaskKind, DetailTab, DiffViewMode, InspectorTarget, PendingAsyncTask, RepoSnapshot,
    WorkingFileTarget, COMMIT_PAGE_SIZE,
};
use crate::ui;
use crate::ui::insights::InsightsDialog;
use crate::ui::reorder::ReorderState;
use crate::ui::search_panel::SearchState;
use crate::ui::syntax::SyntaxHighlighter;
use crate::watcher::RepositoryWatcher;
use git2::Oid;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const STATUS_NOTICE_DURATION: Duration = Duration::from_secs(4);

/// GPU-uploaded RGBA texture metadata for an old or new image diff panel.
pub struct UploadedImageTexture {
    pub width: usize,
    pub height: usize,
    pub byte_len: usize,
    pub texture: egui::TextureHandle,
}

/// Cached GPU image diff pair keyed by `(inspector, path, working_target)`.
pub struct CachedImageTextures {
    pub key: String,
    pub old: Option<UploadedImageTexture>,
    pub new: Option<UploadedImageTexture>,
}

/// Per-repository state owned by an open repository tab.
pub struct RepoTab {
    pub repo: Repository,
    pub path: String,
    pub display_name: String,
    pub snapshot: RepoSnapshot,
    pub inspector: InspectorTarget,
    pub selected_file: Option<usize>,
    pub selected_working_file: Option<WorkingFileTarget>,
    pub compare_base: Option<(Oid, String)>,
    pub diff_mode: DiffViewMode,
    pub detail_tab: DetailTab,
    pub file_view_mode: FileViewMode,
    pub diff_search_query: String,
    pub diff_search_match_idx: usize,
    pub diff_hunk_cursor: usize,
    pub diff_scroll_target_row: Option<usize>,
    pub diff_selected_lines: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>>,
    pub image_diff_cache: Option<CachedImageTextures>,
    pub inline_commit: CommitDraft,
    pub search_state: SearchState,
    pub show_search: bool,
    pub reorder_state: ReorderState,
    pub watcher: Option<RepositoryWatcher>,
    pub fs_changes_detected: bool,
}

impl RepoTab {
    /// Initialize a brand new repository and return an opened tab for it.
    pub fn init_at(path: &str, settings: &Settings) -> Result<Self, String> {
        let repo = Repository::init(Path::new(path), false).map_err(|e| format!("{}", e))?;
        Ok(Self::from_repo(repo, settings, true))
    }

    /// Build a [`RepoTab`] around an already opened [`Repository`].
    pub fn from_repo(
        repo: Repository,
        settings: &Settings,
        prefer_working_tree: bool,
    ) -> Self {
        let watcher = repo
            .workdir()
            .and_then(|wd| RepositoryWatcher::new(wd).ok());

        let path_buf = repo
            .workdir()
            .unwrap_or_else(|| repo.git_dir());
        let canonical = std::fs::canonicalize(path_buf).unwrap_or_else(|_| path_buf.to_path_buf());
        let path = canonical.to_string_lossy().into_owned();
        let display_name = canonical
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(path.as_str())
            .to_string();

        let mut tab = Self {
            repo,
            path,
            display_name,
            snapshot: RepoSnapshot::default(),
            inspector: InspectorTarget::None,
            selected_file: None,
            selected_working_file: None,
            compare_base: None,
            diff_mode: DiffViewMode::Unified,
            detail_tab: DetailTab::Diff,
            file_view_mode: settings.default_file_view,
            diff_search_query: String::new(),
            diff_search_match_idx: 0,
            diff_hunk_cursor: 0,
            diff_scroll_target_row: None,
            diff_selected_lines: std::collections::BTreeMap::new(),
            image_diff_cache: None,
            inline_commit: CommitDraft::default(),
            search_state: SearchState::default(),
            show_search: false,
            reorder_state: ReorderState::default(),
            watcher,
            fs_changes_detected: false,
        };

        tab.refresh(settings);

        if prefer_working_tree || !tab.snapshot.working_tree.is_clean() {
            tab.inspector = InspectorTarget::WorkingTree;
        } else if let Some(head_oid) = tab.snapshot.head_oid {
            tab.select_commit(head_oid);
        } else if let Some(first) = tab.snapshot.commits.first() {
            tab.select_commit(first.id());
        }

        tab
    }

    /// Refresh cached repository state and keep selection consistent.
    pub fn refresh(&mut self, settings: &Settings) {
        self.snapshot.refresh(&mut self.repo, settings);
        self.image_diff_cache = None;
        self.fs_changes_detected = false;
        if let Some(ref watcher) = self.watcher {
            let _ = watcher.poll_events();
        }

        match &self.inspector {
            InspectorTarget::Commit(oid) => {
                if !self.snapshot.commit_index_by_oid.contains_key(oid) {
                    self.inspector = self
                        .snapshot
                        .commits
                        .first()
                        .map(|c| InspectorTarget::Commit(c.id()))
                        .unwrap_or(InspectorTarget::None);
                    self.selected_file = None;
                }
            }
            InspectorTarget::Compare { .. } => {}
            InspectorTarget::WorkingTree => {
                if let Some(ref target) = self.selected_working_file {
                    let still_exists = if target.staged {
                        self.snapshot
                            .working_tree
                            .staged
                            .iter()
                            .any(|f| f.path == target.path)
                    } else {
                        self.snapshot
                            .working_tree
                            .unstaged
                            .iter()
                            .any(|f| f.path == target.path)
                    };
                    if !still_exists {
                        self.selected_working_file = None;
                    }
                }
            }
            InspectorTarget::None => {}
        }
    }

    pub fn select_commit(&mut self, oid: Oid) {
        self.inspector = InspectorTarget::Commit(oid);
        self.selected_file = Some(0);
        self.selected_working_file = None;
        self.diff_selected_lines.clear();
    }

    pub fn select_working_tree(&mut self) {
        self.inspector = InspectorTarget::WorkingTree;
        self.selected_file = None;
        self.diff_selected_lines.clear();
    }

    pub fn select_working_file(&mut self, target: WorkingFileTarget) {
        self.inspector = InspectorTarget::WorkingTree;
        self.selected_working_file = Some(target);
        self.selected_file = None;
        self.diff_selected_lines.clear();
    }

    pub fn is_dirty(&self) -> bool {
        !self.snapshot.working_tree.is_clean()
    }

    pub fn head_label(&self) -> &str {
        if self.snapshot.is_detached {
            "detached"
        } else {
            self.snapshot
                .head
                .as_ref()
                .map(|r| r.short_name.as_str())
                .unwrap_or("unborn")
        }
    }
}

/// The main application state.
pub struct GitClientApp {
    // Multi-repo tabs & workspace state
    pub tabs: Vec<RepoTab>,
    pub active_tab: Option<usize>,
    pub show_launcher: bool,
    pub open_path: String,
    pub recent_repos: RecentRepositories,
    pub workspaces: WorkspaceStore,

    // Global status & UI preferences
    pub error_msg: Option<String>,
    pub success_msg: Option<String>,
    pub success_set_at: Option<Instant>,
    pub graph_split_ratio: f32,
    pub show_sidebar: bool,
    pub show_top_panel: bool,
    pub show_bottom_panel: bool,
    pub show_commit_panel: bool,
    pub show_commit_graph: bool,
    pub scroll_to_head_requested: bool,
    pub dark_mode: bool,
    pub highlighter: SyntaxHighlighter,

    // Dialogs
    pub clone_dialog: CloneDialog,
    pub init_path: String,
    pub show_init_dialog: bool,
    pub about_dialog: AboutDialog,
    pub new_branch_dialog: NewBranchDialog,
    pub delete_branch_dialog: DeleteBranchDialog,
    pub rename_branch_dialog: RenameBranchDialog,
    pub commit_dialog: CommitDialog,
    pub tag_dialog: TagDialog,
    pub remote_dialog: RemoteDialog,
    pub merge_dialog: MergeDialog,
    pub ssh_dialog: SshKeyDialog,
    pub settings_dialog: SettingsDialog,
    pub confirm_dialog: ConfirmDialog,
    pub auth_dialog: AuthDialog,
    pub workspace_dialog: WorkspaceDialog,
    pub stash_dialog: StashDialog,
    pub file_history_dialog: FileHistoryDialog,
    pub insights_dialog: InsightsDialog,
    pub host_pr_dialog: HostPrDialog,
    pub create_repo_dialog: CreateRemoteRepoDialog,
    pub onboarding_dialog: RepoOnboardingDialog,

    // Infrastructure
    pub settings: Settings,
    pub accounts: AccountManager,
    pub host_repo_cache: HostRepoCache,
    host_api_tx: std::sync::mpsc::Sender<(HostApiContext, HostApiOutcome)>,
    host_api_rx: std::sync::mpsc::Receiver<(HostApiContext, HostApiOutcome)>,
    pub persist_settings: bool,
    pub(crate) layout_dirty_at: Option<Instant>,
    pub activity_log: ActivityLog,
    pub async_task: Option<PendingAsyncTask>,
}

impl GitClientApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup_repo: Option<&str>) -> Self {
        let settings = Settings::load();
        fonts::apply_typography(&cc.egui_ctx, &settings.fonts);
        Self::apply_theme(&cc.egui_ctx, settings.dark_mode);
        let recent_repos = RecentRepositories::load();
        let workspaces = WorkspaceStore::load();
        let accounts = AccountManager::load();

        Self::init_with_all_stores(
            settings,
            recent_repos,
            workspaces,
            accounts,
            startup_repo,
            true,
        )
    }

    /// Construct app state with explicit stores (used by [`Self::new`] and tests).
    #[cfg(test)]
    pub(crate) fn init_with_stores(
        settings: Settings,
        recent_repos: RecentRepositories,
        workspaces: WorkspaceStore,
        startup_repo: Option<&str>,
        persist_settings: bool,
    ) -> Self {
        Self::init_with_all_stores(
            settings,
            recent_repos,
            workspaces,
            AccountManager::default(),
            startup_repo,
            persist_settings,
        )
    }

    fn init_with_all_stores(
        settings: Settings,
        recent_repos: RecentRepositories,
        workspaces: WorkspaceStore,
        accounts: AccountManager,
        startup_repo: Option<&str>,
        persist_settings: bool,
    ) -> Self {
        let restore_paths = if settings.reopen_last_repos {
            settings.last_open_repos.clone()
        } else {
            Vec::new()
        };
        let restore_active = settings.last_active_repo;
        let (host_api_tx, host_api_rx) = std::sync::mpsc::channel();

        let mut app = Self {
            tabs: Vec::new(),
            active_tab: None,
            show_launcher: false,
            open_path: settings.last_path.clone(),
            recent_repos,
            workspaces,

            error_msg: None,
            success_msg: None,
            success_set_at: None,
            graph_split_ratio: settings.graph_split_ratio.clamp(0.2, 0.8),
            show_sidebar: settings.show_sidebar,
            show_top_panel: settings.show_top_panel,
            show_bottom_panel: settings.show_bottom_panel,
            show_commit_panel: settings.show_commit_panel,
            show_commit_graph: settings.show_commit_graph,
            scroll_to_head_requested: false,
            dark_mode: settings.dark_mode,
            highlighter: SyntaxHighlighter::new(),

            clone_dialog: CloneDialog::default(),
            init_path: String::new(),
            show_init_dialog: false,
            about_dialog: AboutDialog::default(),
            new_branch_dialog: NewBranchDialog::default(),
            delete_branch_dialog: DeleteBranchDialog::default(),
            rename_branch_dialog: RenameBranchDialog::default(),
            commit_dialog: CommitDialog::default(),
            tag_dialog: TagDialog::default(),
            remote_dialog: RemoteDialog::default(),
            merge_dialog: MergeDialog::default(),
            ssh_dialog: SshKeyDialog::default(),
            settings_dialog: SettingsDialog::new(settings.clone()),
            confirm_dialog: ConfirmDialog::default(),
            auth_dialog: AuthDialog::default(),
            workspace_dialog: WorkspaceDialog::new(),
            stash_dialog: StashDialog::default(),
            file_history_dialog: FileHistoryDialog::default(),
            insights_dialog: InsightsDialog::default(),
            host_pr_dialog: HostPrDialog::default(),
            create_repo_dialog: CreateRemoteRepoDialog::default(),
            onboarding_dialog: RepoOnboardingDialog::default(),

            settings,
            accounts,
            host_repo_cache: HostRepoCache::default(),
            host_api_tx,
            host_api_rx,
            persist_settings,
            layout_dirty_at: None,
            activity_log: ActivityLog::new(),
            async_task: None,
        };

        if !restore_paths.is_empty() {
            let mut restored_count = 0usize;
            for path in &restore_paths {
                if app.open_repo_into_tabs(path, false).is_ok() {
                    restored_count += 1;
                } else {
                    app.activity_log.add(LogEntry::warning(&format!(
                        "Skipped missing session repository: {}",
                        path
                    )));
                }
            }
            if !app.tabs.is_empty() {
                let target_idx = restore_active.min(app.tabs.len() - 1);
                app.active_tab = Some(target_idx);
                app.show_launcher = false;
                if startup_repo.is_none() && restored_count > 0 {
                    app.set_ok(format!(
                        "Restored {} repository tab(s)",
                        restored_count
                    ));
                }
            }
            app.sync_session_repos();
        }

        if let Some(path) = startup_repo {
            app.open_repo(path);
        }

        app
    }

    /// Apply dark or light visuals consistently to egui.
    pub fn apply_theme(ctx: &egui::Context, dark_mode: bool) {
        let mut visuals = if dark_mode {
            let mut v = egui::Visuals::dark();
            v.override_text_color = Some(egui::Color32::from_rgb(220, 224, 232));
            v.selection.bg_fill = egui::Color32::from_rgb(48, 92, 160);
            v.hyperlink_color = egui::Color32::from_rgb(96, 165, 250);
            v.widgets.active.bg_fill = egui::Color32::from_rgb(46, 78, 134);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(42, 62, 102);
            v.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 37, 46);
            v.extreme_bg_color = egui::Color32::from_rgb(18, 20, 27);
            v.faint_bg_color = egui::Color32::from_rgb(25, 28, 36);
            v.window_fill = egui::Color32::from_rgb(28, 31, 40);
            v.panel_fill = egui::Color32::from_rgb(24, 27, 35);
            v
        } else {
            let mut v = egui::Visuals::light();
            v.selection.bg_fill = egui::Color32::from_rgb(56, 118, 210);
            v.extreme_bg_color = egui::Color32::from_rgb(252, 253, 255);
            v.faint_bg_color = egui::Color32::from_rgb(242, 244, 248);
            v
        };
        visuals.window_corner_radius = egui::CornerRadius::same(6);
        ctx.set_visuals(visuals);
        ctx.all_styles_mut(|style| {
            style.spacing.scroll = egui::style::ScrollStyle {
                floating: true,
                bar_width: 5.0,
                floating_width: 2.5,
                floating_allocated_width: 0.0,
                handle_min_length: 16.0,
                bar_inner_margin: 3.0,
                bar_outer_margin: 2.0,
                foreground_color: true,
                dormant_background_opacity: 0.0,
                active_background_opacity: 0.10,
                interact_background_opacity: 0.22,
                dormant_handle_opacity: 0.26,
                active_handle_opacity: 0.45,
                interact_handle_opacity: 0.65,
                ..egui::style::ScrollStyle::floating()
            };
        });
    }

    pub(crate) fn set_ok(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.error_msg = None;
        self.success_msg = Some(m.clone());
        self.success_set_at = Some(Instant::now());
        self.activity_log.add(LogEntry::info(&m));
    }

    pub(crate) fn set_err(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.success_msg = None;
        self.success_set_at = None;
        self.error_msg = Some(m.clone());
        self.activity_log.add(LogEntry::error(&m));
    }

    pub(crate) fn clear_status_notices(&mut self) {
        self.error_msg = None;
        self.success_msg = None;
        self.success_set_at = None;
    }

    // Active tab helpers

    /// Index of the selected tab (even when the launcher `+` screen is temporarily open).
    pub fn active_tab_index(&self) -> Option<usize> {
        self.active_tab.filter(|&i| i < self.tabs.len())
    }

    /// Reference to the active tab (regardless of `show_launcher`).
    pub fn active_tab(&self) -> Option<&RepoTab> {
        self.active_tab_index().map(|i| &self.tabs[i])
    }

    /// Mutable reference to the active tab.
    pub fn active_tab_mut(&mut self) -> Option<&mut RepoTab> {
        self.active_tab_index().map(|i| &mut self.tabs[i])
    }

    /// Index of the currently visible repository tab (`None` if launcher is open or no tabs).
    pub fn visible_tab_index(&self) -> Option<usize> {
        if self.show_launcher {
            None
        } else {
            self.active_tab_index()
        }
    }

    /// Schedule debounced persistence of window and panel sizes/layout.
    pub(crate) fn mark_layout_dirty(&mut self) {
        self.layout_dirty_at = Some(Instant::now());
    }

    fn sync_layout_into_settings(&mut self) -> bool {
        let mut changed = false;
        if (self.settings.graph_split_ratio - self.graph_split_ratio).abs() > 0.001 {
            self.settings.graph_split_ratio = self.graph_split_ratio;
            changed = true;
        }
        if self.settings.show_sidebar != self.show_sidebar {
            self.settings.show_sidebar = self.show_sidebar;
            changed = true;
        }
        if self.settings.show_top_panel != self.show_top_panel {
            self.settings.show_top_panel = self.show_top_panel;
            changed = true;
        }
        if self.settings.show_bottom_panel != self.show_bottom_panel {
            self.settings.show_bottom_panel = self.show_bottom_panel;
            changed = true;
        }
        if self.settings.show_commit_panel != self.show_commit_panel {
            self.settings.show_commit_panel = self.show_commit_panel;
            changed = true;
        }
        if self.settings.show_commit_graph != self.show_commit_graph {
            self.settings.show_commit_graph = self.show_commit_graph;
            changed = true;
        }
        changed
    }

    fn capture_viewport_and_flush_layout(&mut self, ctx: &egui::Context) {
        let mut changed = self.sync_layout_into_settings();
        let (inner_rect, outer_rect, maximized) = ctx.input(|i| {
            let vp = i.viewport();
            (vp.inner_rect, vp.outer_rect, vp.maximized)
        });
        if let Some(max) = maximized {
            if self.settings.window_maximized != max {
                self.settings.window_maximized = max;
                changed = true;
            }
        }
        if !self.settings.window_maximized {
            if let Some(rect) = inner_rect {
                let w = rect.width();
                let h = rect.height();
                if w >= 400.0
                    && h >= 300.0
                    && ((w - self.settings.window_size[0]).abs() > 1.0
                        || (h - self.settings.window_size[1]).abs() > 1.0)
                {
                    self.settings.window_size = [w, h];
                    changed = true;
                }
            }
            if let Some(pos_rect) = outer_rect.or(inner_rect) {
                let p = [pos_rect.min.x, pos_rect.min.y];
                let diff_pos = match self.settings.window_pos {
                    Some([ox, oy]) => (p[0] - ox).abs() > 1.0 || (p[1] - oy).abs() > 1.0,
                    None => true,
                };
                if diff_pos && p[0].is_finite() && p[1].is_finite() {
                    self.settings.window_pos = Some(p);
                    changed = true;
                }
            }
        }
        if changed {
            self.mark_layout_dirty();
        }
        if let Some(since) = self.layout_dirty_at {
            if since.elapsed().as_millis() >= 450 {
                self.save_settings();
                self.layout_dirty_at = None;
            }
        }
    }

    /// Persist settings only when running against real user config (not unit tests).
    pub(crate) fn save_settings(&self) {
        if self.persist_settings {
            let _ = self.settings.save();
        }
    }

    /// Save the chosen file view mode (`Flat` / `Tree`) as the global default.
    pub fn set_default_file_view(&mut self, mode: FileViewMode) {
        self.settings.default_file_view = mode;
        for tab in &mut self.tabs {
            tab.file_view_mode = mode;
        }
        self.save_settings();
        let label = match mode {
            FileViewMode::Flat => "Flat list",
            FileViewMode::Tree => "Tree view",
        };
        self.set_ok(format!("Default file view set to {}", label));
    }

    /// Persist currently open tabs and active tab index into [`Settings`].
    fn sync_session_repos(&mut self) {
        self.settings.last_open_repos = self.tabs.iter().map(|t| t.path.clone()).collect();
        self.settings.last_active_repo = self.active_tab.unwrap_or(0);
        self.save_settings();
    }

    /// Refresh cached repository state in the active tab and keep selection consistent.
    pub fn refresh_repo(&mut self) {
        let settings = self.settings.clone();
        if let Some(tab) = self.active_tab_mut() {
            tab.refresh(&settings);
        }
    }

    /// Refresh all open repository tabs (e.g. after changing global status filters).
    pub fn refresh_all_repos(&mut self) {
        let settings = self.settings.clone();
        for tab in &mut self.tabs {
            tab.refresh(&settings);
        }
    }

    fn find_tab_by_git_dir(&self, git_dir: &Path) -> Option<usize> {
        let target = canon_path(git_dir);
        self.tabs
            .iter()
            .position(|t| canon_path(t.repo.git_dir()) == target)
    }

    /// Open a repository into `self.tabs` without modifying `sync_session_repos`
    /// unless `persist` is `true` (lets batch/startup restores write settings once).
    fn open_repo_into_tabs(&mut self, path: &str, persist: bool) -> Result<usize, String> {
        let discovered = Repository::discover(Path::new(path))
            .or_else(|_| Repository::open(Path::new(path)))
            .map_err(|e| format!("{}", e))?;

        let idx = if let Some(existing_idx) = self.find_tab_by_git_dir(discovered.git_dir()) {
            self.tabs[existing_idx].refresh(&self.settings);
            existing_idx
        } else {
            let tab = RepoTab::from_repo(discovered, &self.settings, false);
            self.tabs.push(tab);
            self.tabs.len() - 1
        };

        let path_str = self.tabs[idx].path.clone();
        self.active_tab = Some(idx);
        self.show_launcher = false;
        self.settings.last_path = path_str.clone();
        self.recent_repos.add(&path_str);

        if persist {
            self.sync_session_repos();
        }
        Ok(idx)
    }

    /// Open a repository at the given path (or focus its existing tab).
    pub fn open_repo(&mut self, path: &str) {
        match self.open_repo_into_tabs(path, true) {
            Ok(idx) => {
                let name = self.tabs[idx].display_name.clone();
                let full_path = self.tabs[idx].path.clone();
                self.set_ok(format!("Opened {} ({})", name, full_path));
            }
            Err(e) => {
                if Path::new(path).is_dir() {
                    self.set_err(format!("Not a Git repository: {}", path));
                    let profile = crate::git::config::load_profile(None);
                    self.onboarding_dialog.open_for_folder(path, profile);
                } else {
                    self.set_err(format!("Failed to open repository: {}", e));
                }
            }
        }
    }

    pub fn handle_onboarding_action(&mut self, action: OnboardingAction) {
        match action {
            OnboardingAction::SaveGitConfig(profile) => {
                match crate::git::config::save_profile(&profile, None) {
                    Ok(()) => {
                        self.onboarding_dialog.profile = profile;
                        self.onboarding_dialog.error = None;
                        self.onboarding_dialog.step = OnboardingStep::ConfirmInit;
                        self.set_ok("Saved global Git configuration");
                    }
                    Err(e) => {
                        self.onboarding_dialog.error =
                            Some(format!("Failed to save Git config: {}", e));
                    }
                }
            }
            OnboardingAction::ConfirmInit(path) => {
                self.error_msg = None;
                self.init_repo(&path);
            }
        }
    }

    /// Initialize a new repository at the given path and open it in a tab.
    pub fn init_repo(&mut self, path: &str) {
        match RepoTab::init_at(path, &self.settings) {
            Ok(tab) => {
                let path_str = tab.path.clone();
                self.settings.last_path = path_str.clone();
                self.recent_repos.add(&path_str);
                self.tabs.push(tab);
                self.active_tab = Some(self.tabs.len() - 1);
                self.show_launcher = false;
                self.sync_session_repos();
                self.set_ok("Repository initialized successfully");
            }
            Err(e) => {
                self.set_err(format!("Failed to init repository: {}", e));
            }
        }
    }

    /// Switch focus to tab `idx` and leave the launcher view.
    pub fn switch_tab(&mut self, idx: usize) {
        if idx < self.tabs.len() {
            self.active_tab = Some(idx);
            self.show_launcher = false;
            self.confirm_dialog.pending = None;
            self.sync_session_repos();
        }
    }

    /// Show the `+` start/launcher screen while keeping open repository tabs intact.
    pub fn open_launcher(&mut self) {
        self.show_launcher = true;
    }

    /// Return from the `+` launcher screen back to open tabs.
    pub fn back_to_tabs(&mut self) {
        if !self.tabs.is_empty() {
            if self.active_tab.is_none() {
                self.active_tab = Some(0);
            }
            self.show_launcher = false;
        }
    }

    /// Close repository tab at `idx`.
    pub fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let closed_name = self.tabs[idx].display_name.clone();
        self.tabs.remove(idx);
        self.confirm_dialog.pending = None;
        self.auth_dialog.open = false;

        if self.tabs.is_empty() {
            self.active_tab = None;
            self.show_launcher = false;
        } else {
            let current = self.active_tab.unwrap_or(0);
            let next = if current > idx {
                current - 1
            } else if current >= self.tabs.len() {
                self.tabs.len() - 1
            } else {
                current
            };
            self.active_tab = Some(next);
        }

        self.sync_session_repos();
        self.set_ok(format!("Closed repository '{}'", closed_name));
    }

    /// Close the currently active repository tab.
    pub fn close_repo(&mut self) {
        if let Some(idx) = self.active_tab_index() {
            self.close_tab(idx);
        }
    }

    /// Close all open repository tabs.
    pub fn close_all_tabs(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.clear();
        self.active_tab = None;
        self.show_launcher = false;
        self.confirm_dialog.pending = None;
        self.auth_dialog.open = false;
        self.sync_session_repos();
        self.set_ok("Closed all repository tabs");
    }

    // Workspaces

    /// Open every repository in the named workspace as tabs, replacing current tabs.
    pub fn open_workspace(&mut self, name: &str) {
        let Some(ws) = self.workspaces.find(name).cloned() else {
            self.set_err(format!("Workspace '{}' not found", name));
            return;
        };

        self.tabs.clear();
        self.active_tab = None;
        self.confirm_dialog.pending = None;
        self.settings.active_workspace = Some(ws.name.clone());

        if ws.repo_paths.is_empty() {
            self.show_launcher = true;
            self.sync_session_repos();
            self.set_ok(format!(
                "Workspace '{}' activated (no repositories configured yet)",
                ws.name
            ));
            return;
        }

        let mut opened = 0usize;
        let mut failed: Vec<String> = Vec::new();
        for p in &ws.repo_paths {
            match self.open_repo_into_tabs(p, false) {
                Ok(_) => opened += 1,
                Err(e) => {
                    failed.push(p.clone());
                    self.activity_log.add(LogEntry::warning(&format!(
                        "Workspace '{}' could not open '{}': {}",
                        ws.name, p, e
                    )));
                }
            }
        }

        if !self.tabs.is_empty() {
            self.active_tab = Some(0);
            self.show_launcher = false;
        } else {
            self.show_launcher = true;
        }
        self.sync_session_repos();

        if failed.is_empty() {
            self.set_ok(format!(
                "Opened workspace '{}' ({} repositories)",
                ws.name, opened
            ));
        } else if opened > 0 {
            self.set_ok(format!(
                "Opened {} of {} repos in workspace '{}' ({} missing)",
                opened,
                ws.repo_paths.len(),
                ws.name,
                failed.len()
            ));
        } else {
            self.set_err(format!(
                "None of the {} repositories in workspace '{}' could be opened",
                ws.repo_paths.len(),
                ws.name
            ));
        }
    }

    /// Save the currently open tabs into a named workspace (creates or updates).
    pub fn save_open_tabs_as_workspace(&mut self, name: &str) {
        let paths: Vec<String> = self.tabs.iter().map(|t| t.path.clone()).collect();
        let count = paths.len();
        match self.workspaces.upsert_from_paths(name, paths) {
            Ok(()) => {
                self.settings.active_workspace = Some(name.trim().to_string());
                self.save_settings();
                self.set_ok(format!(
                    "Saved workspace '{}' with {} repository(ies)",
                    name.trim(),
                    count
                ));
            }
            Err(e) => self.set_err(e),
        }
    }

    /// Handle actions emitted from [`WorkspaceDialog`].
    pub fn handle_workspace_dialog_action(&mut self, action: WorkspaceDialogAction) {
        match action {
            WorkspaceDialogAction::OpenWorkspace(name) => self.open_workspace(&name),
            WorkspaceDialogAction::SaveFromOpenTabs(name) => {
                self.save_open_tabs_as_workspace(&name);
            }
            WorkspaceDialogAction::CreateEmpty(name) => match self.workspaces.create(&name) {
                Ok(()) => {
                    self.settings.active_workspace = Some(name.trim().to_string());
                    self.save_settings();
                    self.set_ok(format!("Created workspace '{}'", name.trim()));
                }
                Err(e) => self.set_err(e),
            },
            WorkspaceDialogAction::Rename { old_name, new_name } => {
                match self.workspaces.rename(&old_name, &new_name) {
                    Ok(()) => {
                        if self.settings.active_workspace.as_deref() == Some(old_name.as_str()) {
                            self.settings.active_workspace = Some(new_name.trim().to_string());
                            self.save_settings();
                        }
                        self.set_ok(format!("Renamed workspace '{}' → '{}'", old_name, new_name));
                    }
                    Err(e) => self.set_err(e),
                }
            }
            WorkspaceDialogAction::Delete(name) => {
                if self.workspaces.delete(&name) {
                    if self.settings.active_workspace.as_deref() == Some(name.as_str()) {
                        self.settings.active_workspace = None;
                        self.save_settings();
                    }
                    self.set_ok(format!("Deleted workspace '{}'", name));
                }
            }
            WorkspaceDialogAction::AddRepo { workspace, path } => {
                if Repository::discover(Path::new(&path))
                    .or_else(|_| Repository::open(Path::new(&path)))
                    .is_err()
                {
                    self.set_err(format!("Not a Git repository: {}", path));
                    return;
                }
                match self.workspaces.add_repo(&workspace, &path) {
                    Ok(true) => self.set_ok(format!("Added repository to '{}'", workspace)),
                    Ok(false) => self.set_ok(format!("Repository already in '{}'", workspace)),
                    Err(e) => self.set_err(e),
                }
            }
            WorkspaceDialogAction::RemoveRepo { workspace, path } => {
                if self.workspaces.remove_repo(&workspace, &path) {
                    self.set_ok(format!("Removed repository from '{}'", workspace));
                }
            }
            WorkspaceDialogAction::OpenSingleRepo(path) => {
                self.open_repo(&path);
            }
            WorkspaceDialogAction::ExportWorkspaces(path) => {
                match self.workspaces.save_to(&path) {
                    Ok(()) => self.set_ok(format!("Exported workspaces to {}", path.display())),
                    Err(e) => self.set_err(format!("Workspace export failed: {}", e)),
                }
            }
            WorkspaceDialogAction::ImportWorkspaces(path) => {
                match self.workspaces.import_from(&path) {
                    Ok(count) => self.set_ok(format!(
                        "Imported {} workspace(s) from {}",
                        count,
                        path.display()
                    )),
                    Err(e) => self.set_err(e),
                }
            }
        }
    }

    // Selection helpers

    pub fn select_commit(&mut self, oid: Oid) {
        if let Some(tab) = self.active_tab_mut() {
            tab.select_commit(oid);
        }
    }

    pub fn select_working_tree(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.select_working_tree();
        }
    }

    pub fn select_working_file(&mut self, target: WorkingFileTarget) {
        if let Some(tab) = self.active_tab_mut() {
            tab.select_working_file(target);
        }
    }

    /// Increase commit history display count on the active repository tab.
    pub fn load_more_commits(&mut self, extra: usize) {
        let settings = self.settings.clone();
        if let Some(tab) = self.active_tab_mut() {
            tab.snapshot
                .load_more_commits(&mut tab.repo, &settings, extra.max(COMMIT_PAGE_SIZE));
        }
    }

    /// Open the Save Stash modal dialog.
    pub fn open_stash_dialog(&mut self) {
        self.stash_dialog.open_fresh();
    }

    pub fn clear_compare_base(&mut self) {
        if let Some(tab) = self.active_tab_mut() {
            tab.compare_base = None;
        }
    }

    /// Pin a base commit for A..B comparison.
    pub fn set_compare_base(&mut self, oid: Oid, label: String) {
        let short_lbl = label.clone();
        if let Some(tab) = self.active_tab_mut() {
            tab.compare_base = Some((oid, label));
        }
        self.set_ok(format!("Compare base set to {}", short_lbl));
    }

    /// Compare two commits (`base -> target`) in the inspector panel.
    pub fn compare_commits(&mut self, base: Oid, target: Oid) {
        if base == target {
            self.set_err("Choose two different commits/branches to compare");
            return;
        }
        if let Some(tab) = self.active_tab_mut() {
            tab.inspector = InspectorTarget::Compare { base, target };
            tab.selected_file = Some(0);
            tab.selected_working_file = None;
            tab.detail_tab = DetailTab::Diff;
            tab.diff_scroll_target_row = None;
        }
        let b = base.to_string();
        let t = target.to_string();
        self.set_ok(format!(
            "Comparing {} .. {}",
            &b[..7.min(b.len())],
            &t[..7.min(t.len())]
        ));
    }

    /// Load and display commit history for a specific relative file path.
    pub fn open_file_history(&mut self, rel_path: String) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.file_history(&rel_path, 300) {
            Ok(commits) => self.file_history_dialog.show_for(rel_path, commits, None),
            Err(e) => self
                .file_history_dialog
                .show_for(rel_path, Vec::new(), Some(e.to_string())),
        }
    }

    /// Open Blame for `rel_path` at the latest commit that modified it (or HEAD).
    pub fn blame_working_file_at_head(&mut self, rel_path: &str) {
        let Some(tab_idx) = self.active_tab_index() else {
            return;
        };
        let target_oid = self.tabs[tab_idx]
            .repo
            .file_history(rel_path, 1)
            .ok()
            .and_then(|commits| commits.into_iter().next().map(|c| c.id()))
            .or(self.tabs[tab_idx].snapshot.head_oid);
        let Some(commit_oid) = target_oid else {
            self.set_err("No commit history yet to blame");
            return;
        };
        let settings = self.settings.clone();
        let highlighter = &self.highlighter;
        let tab = &mut self.tabs[tab_idx];
        let file_idx = tab
            .snapshot
            .ensure_commit_details(&tab.repo, commit_oid, &settings, highlighter)
            .and_then(|d| d.patches.iter().position(|p| p.patch.path == rel_path));

        tab.inspector = InspectorTarget::Commit(commit_oid);
        tab.detail_tab = DetailTab::Blame;
        tab.selected_working_file = None;
        tab.selected_file = file_idx.or(Some(0));
        let _ = tab.snapshot.ensure_blame(&tab.repo, commit_oid, rel_path);
    }

    /// Open a working-directory file in the user's configured external editor or OS handler.
    pub fn open_path_in_editor(&mut self, rel_path: &str) {
        let Some(wd) = self.active_tab().and_then(|t| t.repo.workdir()) else {
            self.set_err("Cannot open file in a bare repository");
            return;
        };
        let abs = wd.join(rel_path);
        if !abs.exists() {
            self.set_err(format!("File does not exist on disk: {}", abs.display()));
            return;
        }
        match launch_in_external_editor(&abs, false) {
            Ok(_) => self.set_ok(format!("Opened '{}' externally", rel_path)),
            Err(e) => self.set_err(format!("Could not launch editor: {}", e)),
        }
    }

    /// Open the active repository folder in an external editor (e.g. BM_codium / VSCodium / VS Code).
    pub fn open_repo_in_editor(&mut self) {
        let Some(wd) = self.active_tab().and_then(|t| t.repo.workdir()) else {
            self.set_err("Cannot open a bare repository in an editor");
            return;
        };
        match launch_in_external_editor(&wd, true) {
            Ok(_) => self.set_ok(format!("Opened '{}' in external editor", wd.display())),
            Err(e) => self.set_err(format!("Could not launch editor: {}", e)),
        }
    }

    /// Start Interactive Rebase from `HEAD` down to (and including) `target_oid`.
    pub fn start_interactive_rebase_to(&mut self, target_oid: Oid) {
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        match tab.repo.head_commits() {
            Ok(head_commits) => {
                if let Some(pos) = head_commits.iter().position(|c| c.id() == target_oid) {
                    let count = (pos + 1).min(head_commits.len());
                    tab.reorder_state.num_commits = count;
                    tab.reorder_state.start(&head_commits, count);
                } else {
                    self.set_err("Commit is not on current HEAD history");
                }
            }
            Err(e) => self.set_err(format!("Cannot load HEAD history: {}", e)),
        }
    }

    // Async network operations

    pub fn start_fetch_ext(&mut self, prune: bool) {
        let Some(remote) = self.active_tab().map(|t| t.snapshot.active_remote.clone()) else {
            return;
        };
        self.start_fetch_with_auth(remote, prune, None);
    }

    pub fn start_fetch_with_auth(
        &mut self,
        remote: String,
        prune: bool,
        auth: Option<(String, String)>,
    ) {
        if self.async_task.is_some() {
            return;
        }
        let Some(tab) = self.active_tab() else { return };
        let git_dir = tab.repo.git_dir().to_path_buf();
        self.async_task = Some(PendingAsyncTask::spawn_fetch(git_dir, remote, prune, auth));
    }

    pub fn start_pull_ext(&mut self, rebase: bool) {
        let Some(remote) = self.active_tab().map(|t| t.snapshot.active_remote.clone()) else {
            return;
        };
        self.start_pull_with_auth(remote, rebase, None);
    }

    pub fn start_pull_with_auth(
        &mut self,
        remote: String,
        rebase: bool,
        auth: Option<(String, String)>,
    ) {
        if self.async_task.is_some() {
            return;
        }
        let Some(tab) = self.active_tab() else { return };
        let git_dir = tab.repo.git_dir().to_path_buf();
        self.async_task = Some(PendingAsyncTask::spawn_pull(git_dir, remote, rebase, auth));
    }

    pub fn start_push_ext(&mut self, force_with_lease: bool, push_tags: bool) {
        let Some(remote) = self.active_tab().map(|t| t.snapshot.active_remote.clone()) else {
            return;
        };
        if force_with_lease {
            self.confirm_dialog
                .open_with(PendingConfirmAction::ForcePushWithLease { remote });
            return;
        }
        self.start_push_with_auth(remote, false, push_tags, None);
    }

    pub fn start_push_with_auth(
        &mut self,
        remote: String,
        force_with_lease: bool,
        push_tags: bool,
        auth: Option<(String, String)>,
    ) {
        if self.async_task.is_some() {
            return;
        }
        let Some(tab) = self.active_tab() else { return };
        let git_dir = tab.repo.git_dir().to_path_buf();
        self.async_task = Some(PendingAsyncTask::spawn_push(
            git_dir,
            remote,
            force_with_lease,
            push_tags,
            auth,
        ));
    }

    pub fn start_clone(&mut self, url: String, dest: PathBuf, bare: bool) {
        self.start_clone_with_auth(url, dest, bare, None);
    }

    pub fn start_clone_with_auth(
        &mut self,
        url: String,
        dest: PathBuf,
        bare: bool,
        auth: Option<(String, String)>,
    ) {
        if self.async_task.is_some() {
            return;
        }
        self.async_task = Some(PendingAsyncTask::spawn_clone(url, dest, bare, auth));
    }

    pub fn start_checkout_pr(
        &mut self,
        remote: String,
        remote_ref: String,
        local_branch: String,
    ) {
        self.start_checkout_pr_with_auth(remote, remote_ref, local_branch, None);
    }

    pub fn start_checkout_pr_with_auth(
        &mut self,
        remote: String,
        remote_ref: String,
        local_branch: String,
        auth: Option<(String, String)>,
    ) {
        if self.async_task.is_some() {
            return;
        }
        let Some(tab) = self.active_tab() else { return };
        let git_dir = tab.repo.git_dir().to_path_buf();
        self.async_task = Some(PendingAsyncTask::spawn_checkout_pr(
            git_dir,
            remote,
            remote_ref,
            local_branch,
            auth,
        ));
    }

    pub fn apply_submitted_auth(&mut self, submitted: SubmittedAuth) {
        if submitted.save_to_store {
            let store = CredentialStore::default();
            if let Err(e) = store.store(&submitted.url, &submitted.username, &submitted.password) {
                self.activity_log
                    .add(LogEntry::warning(&format!("Could not save credentials: {}", e)));
            }
        }
        let creds = Some((submitted.username, submitted.password));
        if let Some(retry) = submitted.retry_op {
            match retry {
                PendingAuthRetry::Fetch { remote, prune } => {
                    self.start_fetch_with_auth(remote, prune, creds);
                }
                PendingAuthRetry::Pull { remote, rebase } => {
                    self.start_pull_with_auth(remote, rebase, creds);
                }
                PendingAuthRetry::Push {
                    remote,
                    force_with_lease,
                    push_tags,
                } => {
                    self.start_push_with_auth(remote, force_with_lease, push_tags, creds);
                }
                PendingAuthRetry::Clone { url, dest, bare } => {
                    self.start_clone_with_auth(url, dest, bare, creds);
                }
                PendingAuthRetry::CheckoutPr {
                    remote,
                    remote_ref,
                    local_branch,
                } => {
                    self.start_checkout_pr_with_auth(remote, remote_ref, local_branch, creds);
                }
            }
        }
    }

    fn remote_url_for_tab(&self, tab_idx: usize, remote_name: &str) -> Option<String> {
        self.tabs.get(tab_idx).and_then(|tab| {
            tab.snapshot
                .remotes
                .iter()
                .find(|r| r.name == remote_name)
                .map(|r| r.url.clone())
        })
    }

    fn poll_status_notices(&mut self, ctx: &egui::Context) {
        if let Some(set_at) = self.success_set_at {
            let elapsed = set_at.elapsed();
            if elapsed >= STATUS_NOTICE_DURATION {
                self.success_msg = None;
                self.success_set_at = None;
            } else {
                ctx.request_repaint_after(STATUS_NOTICE_DURATION - elapsed);
            }
        }
    }

    fn poll_async_task(&mut self, ctx: &egui::Context) {
        let Some(ref task) = self.async_task else {
            return;
        };
        match task.receiver.try_recv() {
            Ok(res) => {
                self.async_task = None;
                let originating_tab = res
                    .kind
                    .git_dir()
                    .and_then(|gd| self.find_tab_by_git_dir(gd));

                match res.outcome {
                    Ok(msg) => {
                        if let AsyncTaskKind::Clone { dest, .. } = res.kind {
                            self.clone_dialog.open = false;
                            self.clone_dialog.error = None;
                            let path_str = dest.display().to_string();
                            self.open_repo(&path_str);
                        } else if let Some(idx) = originating_tab {
                            let settings = self.settings.clone();
                            self.tabs[idx].refresh(&settings);
                        }
                        self.set_ok(msg);
                    }
                    Err(err) => {
                        if res.had_conflicts {
                            if let Some(idx) = originating_tab {
                                let settings = self.settings.clone();
                                self.tabs[idx].refresh(&settings);
                                self.tabs[idx].select_working_tree();
                                self.active_tab = Some(idx);
                                self.show_launcher = false;
                            }
                        }
                        if self.clone_dialog.open {
                            self.clone_dialog.error = Some(err.clone());
                        }
                        if !res.had_conflicts && looks_like_http_auth_error(&err) {
                            match &res.kind {
                                AsyncTaskKind::Fetch { remote, prune, .. } => {
                                    if let Some(url) = originating_tab
                                        .and_then(|i| self.remote_url_for_tab(i, remote))
                                    {
                                        if is_http_url(&url) {
                                            self.auth_dialog.prompt_for(
                                                url,
                                                err.clone(),
                                                PendingAuthRetry::Fetch {
                                                    remote: remote.clone(),
                                                    prune: *prune,
                                                },
                                            );
                                        }
                                    }
                                }
                                AsyncTaskKind::Pull { remote, rebase, .. } => {
                                    if let Some(url) = originating_tab
                                        .and_then(|i| self.remote_url_for_tab(i, remote))
                                    {
                                        if is_http_url(&url) {
                                            self.auth_dialog.prompt_for(
                                                url,
                                                err.clone(),
                                                PendingAuthRetry::Pull {
                                                    remote: remote.clone(),
                                                    rebase: *rebase,
                                                },
                                            );
                                        }
                                    }
                                }
                                AsyncTaskKind::Push {
                                    remote,
                                    force_with_lease,
                                    push_tags,
                                    ..
                                } => {
                                    if let Some(url) = originating_tab
                                        .and_then(|i| self.remote_url_for_tab(i, remote))
                                    {
                                        if is_http_url(&url) {
                                            self.auth_dialog.prompt_for(
                                                url,
                                                err.clone(),
                                                PendingAuthRetry::Push {
                                                    remote: remote.clone(),
                                                    force_with_lease: *force_with_lease,
                                                    push_tags: *push_tags,
                                                },
                                            );
                                        }
                                    }
                                }
                                AsyncTaskKind::Clone { url, dest, bare } => {
                                    if is_http_url(url) {
                                        self.auth_dialog.prompt_for(
                                            url.clone(),
                                            err.clone(),
                                            PendingAuthRetry::Clone {
                                                url: url.clone(),
                                                dest: dest.clone(),
                                                bare: *bare,
                                            },
                                        );
                                    }
                                }
                                AsyncTaskKind::CheckoutPr {
                                    remote,
                                    remote_ref,
                                    local_branch,
                                    ..
                                } => {
                                    if let Some(url) = originating_tab
                                        .and_then(|i| self.remote_url_for_tab(i, remote))
                                    {
                                        if is_http_url(&url) {
                                            self.auth_dialog.prompt_for(
                                                url,
                                                err.clone(),
                                                PendingAuthRetry::CheckoutPr {
                                                    remote: remote.clone(),
                                                    remote_ref: remote_ref.clone(),
                                                    local_branch: local_branch.clone(),
                                                },
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        self.set_err(err);
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.async_task = None;
                self.set_err("Background git task terminated unexpectedly");
            }
        }
    }

    // Local git mutations (operating on active tab)

    pub fn commit_changes(&mut self, message: &str, amend: bool) -> Result<(), String> {
        let Some(tab) = self.active_tab() else {
            return Err("No repository open".to_string());
        };
        let sig = tab
            .repo
            .default_signature()
            .map_err(|e| format!("No git user signature configured: {}", e))?;
        let res = if amend {
            tab.repo.amend_commit(message, &sig, &sig)
        } else {
            tab.repo.commit(message, &sig, &sig)
        };
        match res {
            Ok(oid) => {
                let s = oid.to_string();
                let short = &s[..7.min(s.len())];
                let verb = if amend { "Amended" } else { "Committed" };
                self.refresh_repo();
                self.select_commit(oid);
                self.set_ok(format!("{}: {}", verb, short));
                Ok(())
            }
            Err(e) => {
                let msg = format!("Commit failed: {}", e);
                self.set_err(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn create_branch_at(
        &mut self,
        name: &str,
        target: Option<Oid>,
        checkout: bool,
    ) -> Result<(), String> {
        let Some(tab) = self.active_tab() else {
            return Err("No repository open".to_string());
        };
        let target_oid = match target {
            Some(oid) => oid,
            None => tab.repo.head().map_err(|e| format!("No HEAD commit: {}", e))?.target,
        };
        tab.repo
            .create_branch(name, target_oid, false)
            .map_err(|e| format!("Create branch failed: {}", e))?;
        if checkout {
            tab.repo
                .checkout_branch(name)
                .map_err(|e| format!("Branch created, but checkout failed: {}", e))?;
        }
        self.refresh_repo();
        self.set_ok(if checkout {
            format!("Created and checked out branch '{}'", name)
        } else {
            format!("Branch '{}' created", name)
        });
        Ok(())
    }

    pub fn checkout_branch(&mut self, name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.checkout_branch(name) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Checked out branch '{}'", name));
            }
            Err(e) => self.set_err(format!("Checkout '{}' failed: {}", name, e)),
        }
    }

    pub fn checkout_remote_branch(&mut self, remote_name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.checkout_remote_branch(remote_name) {
            Ok(local) => {
                self.refresh_repo();
                self.set_ok(format!(
                    "Checked out local branch '{}' tracking '{}'",
                    local, remote_name
                ));
            }
            Err(e) => self.set_err(format!("Checkout '{}' failed: {}", remote_name, e)),
        }
    }

    pub fn checkout_commit(&mut self, oid: Oid) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.checkout_commit(oid) {
            Ok(()) => {
                self.refresh_repo();
                let s = oid.to_string();
                self.set_ok(format!("Checked out {} (detached HEAD)", &s[..7.min(s.len())]));
            }
            Err(e) => self.set_err(format!("Checkout failed: {}", e)),
        }
    }

    pub fn delete_branch(&mut self, name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.delete_branch(name) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Branch '{}' deleted", name));
            }
            Err(e) => self.set_err(format!("Delete '{}' failed: {}", name, e)),
        }
    }

    pub fn rename_branch(&mut self, old_name: &str, new_name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.rename_branch(old_name, new_name) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Renamed '{}' → '{}'", old_name, new_name));
            }
            Err(e) => self.set_err(format!("Rename failed: {}", e)),
        }
    }

    pub fn merge_branch(&mut self, branch_name: &str, ff_only: bool, no_ff: bool) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.merge_branch(branch_name, ff_only, no_ff) {
            Ok(MergeOutcome::UpToDate) => {
                self.set_ok(format!("Already up to date with '{}'", branch_name));
            }
            Ok(MergeOutcome::FastForward(oid)) => {
                self.refresh_repo();
                let s = oid.to_string();
                self.set_ok(format!("Fast-forwarded '{}' ({})", branch_name, &s[..7.min(s.len())]));
            }
            Ok(MergeOutcome::Merged(oid)) => {
                self.refresh_repo();
                let s = oid.to_string();
                self.set_ok(format!("Merged '{}' ({})", branch_name, &s[..7.min(s.len())]));
            }
            Ok(MergeOutcome::Conflicts(files)) => {
                self.refresh_repo();
                self.select_working_tree();
                self.set_err(format!(
                    "Merge conflicts in {} file(s): {} — resolve conflicts and commit",
                    files.len(),
                    files.join(", ")
                ));
            }
            Err(e) => self.set_err(format!("Merge '{}' failed: {}", branch_name, e)),
        }
    }

    pub fn create_tag_at(
        &mut self,
        name: &str,
        target: Option<Oid>,
        message: Option<&str>,
    ) -> Result<(), String> {
        let Some(tab) = self.active_tab() else {
            return Err("No repository open".to_string());
        };
        let target_oid = match target {
            Some(oid) => oid,
            None => tab.repo.head().map_err(|e| e.to_string())?.target,
        };
        let res = match message {
            Some(msg) => tab.repo.create_annotated_tag(name, target_oid, msg),
            None => tab.repo.create_lightweight_tag(name, target_oid),
        };
        res.map_err(|e| format!("Failed to create tag: {}", e))?;
        self.refresh_repo();
        self.set_ok(format!("Tag '{}' created", name));
        Ok(())
    }

    pub fn cherry_pick_commit(&mut self, oid: Oid) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.cherry_pick(oid) {
            Ok(()) => {
                self.refresh_repo();
                self.select_working_tree();
                let s = oid.to_string();
                let conflicts = self.active_tab().map(|t| t.snapshot.conflict_count()).unwrap_or(0);
                if conflicts > 0 {
                    self.set_err(format!(
                        "Cherry-pick {} has {} conflict(s) — resolve and commit",
                        &s[..7.min(s.len())],
                        conflicts
                    ));
                } else {
                    self.set_ok(format!("Cherry-picked {} into working tree", &s[..7.min(s.len())]));
                }
            }
            Err(e) => self.set_err(format!("Cherry-pick failed: {}", e)),
        }
    }

    pub fn revert_commit(&mut self, oid: Oid) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.revert_commit(oid) {
            Ok(()) => {
                self.refresh_repo();
                self.select_working_tree();
                let s = oid.to_string();
                let conflicts = self.active_tab().map(|t| t.snapshot.conflict_count()).unwrap_or(0);
                if conflicts > 0 {
                    self.set_err(format!(
                        "Revert {} has {} conflict(s) — resolve and commit",
                        &s[..7.min(s.len())],
                        conflicts
                    ));
                } else {
                    self.set_ok(format!("Reverted {} into working tree", &s[..7.min(s.len())]));
                }
            }
            Err(e) => self.set_err(format!("Revert failed: {}", e)),
        }
    }

    pub fn reset_to_commit(&mut self, oid: Oid, kind: git2::ResetType) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.reset_to_commit(oid, kind) {
            Ok(()) => {
                self.refresh_repo();
                self.select_commit(oid);
                let mode = match kind {
                    git2::ResetType::Soft => "soft",
                    git2::ResetType::Mixed => "mixed",
                    git2::ResetType::Hard => "hard",
                };
                let s = oid.to_string();
                self.set_ok(format!("Reset ({}) to {}", mode, &s[..7.min(s.len())]));
            }
            Err(e) => self.set_err(format!("Reset failed: {}", e)),
        }
    }

    pub fn toggle_star(&mut self, oid: Oid) {
        let Some(tab) = self.active_tab_mut() else { return };
        let next = !tab.repo.is_starred(oid);
        tab.repo.set_starred(oid, next);
        if next {
            tab.snapshot.starred_commits.insert(oid);
        } else {
            tab.snapshot.starred_commits.remove(&oid);
        }
    }

    pub fn resolve_conflict(&mut self, path: &str, side: ConflictSide) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.resolve_conflict_side(path, side) {
            Ok(()) => {
                self.refresh_repo();
                let label = match side {
                    ConflictSide::Ours => "ours",
                    ConflictSide::Theirs => "theirs",
                };
                self.set_ok(format!("Resolved '{}' using {}", path, label));
            }
            Err(e) => self.set_err(format!("Conflict resolution failed: {}", e)),
        }
    }

    pub fn resolve_conflict_chunk(
        &mut self,
        path: &str,
        block_idx: usize,
        choice: crate::git::conflict::ConflictChunkChoice,
    ) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.apply_conflict_chunk(path, block_idx, choice) {
            Ok(remaining) => {
                self.refresh_repo();
                if remaining == 0 {
                    self.set_ok(format!(
                        "All conflicts resolved in '{}' — click 'Mark Resolved' to stage",
                        path
                    ));
                } else {
                    self.set_ok(format!(
                        "Resolved conflict #{} in '{}' ({} remaining)",
                        block_idx + 1,
                        path,
                        remaining
                    ));
                }
            }
            Err(e) => self.set_err(format!("Conflict resolution failed: {}", e)),
        }
    }

    pub fn abort_ongoing_op(&mut self) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.abort_operation() {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok("Aborted ongoing operation and restored HEAD");
            }
            Err(e) => self.set_err(format!("Abort failed: {}", e)),
        }
    }

    pub fn delete_remote(&mut self, name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match crate::git::remote::Remote::delete(tab.repo.inner(), name) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Remote '{}' deleted", name));
            }
            Err(e) => self.set_err(format!("Delete remote '{}' failed: {}", name, e)),
        }
    }

    pub fn update_submodule(&mut self, name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match crate::git::submodule::Submodule::update(tab.repo.inner(), name, true) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Updated submodule '{}'", name));
            }
            Err(e) => self.set_err(format!("Submodule update '{}' failed: {}", name, e)),
        }
    }

    pub fn delete_tag(&mut self, name: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.delete_tag(name) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Tag '{}' deleted", name));
            }
            Err(e) => self.set_err(format!("Delete tag '{}' failed: {}", name, e)),
        }
    }

    pub fn stage_files(&mut self, paths: &[&str]) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.stage(paths) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Stage failed: {}", e)),
        }
    }

    pub fn unstage_files(&mut self, paths: &[&str]) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.unstage(paths) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Unstage failed: {}", e)),
        }
    }

    pub fn discard_files(&mut self, paths: &[&str], remove_untracked: bool) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.discard_files(paths, remove_untracked) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Discarded {} file(s)", paths.len()));
            }
            Err(e) => self.set_err(format!("Discard failed: {}", e)),
        }
    }

    pub fn stage_hunk(&mut self, path: &str, hunk: &Hunk) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.stage_hunk(path, hunk) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Stage hunk failed: {}", e)),
        }
    }

    pub fn unstage_hunk(&mut self, path: &str, hunk: &Hunk) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.unstage_hunk(path, hunk) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Unstage hunk failed: {}", e)),
        }
    }

    pub fn discard_hunk(&mut self, path: &str, hunk: &Hunk) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.discard_hunk(path, hunk) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Discard hunk failed: {}", e)),
        }
    }

    pub fn stage_lines(
        &mut self,
        path: &str,
        hunk: &Hunk,
        selected: &std::collections::BTreeSet<usize>,
    ) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.stage_lines(path, hunk, selected) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Stage lines failed: {}", e)),
        }
    }

    pub fn unstage_lines(
        &mut self,
        path: &str,
        hunk: &Hunk,
        selected: &std::collections::BTreeSet<usize>,
    ) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.unstage_lines(path, hunk, selected) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Unstage lines failed: {}", e)),
        }
    }

    pub fn discard_lines(
        &mut self,
        path: &str,
        hunk: &Hunk,
        selected: &std::collections::BTreeSet<usize>,
    ) {
        let Some(tab) = self.active_tab_mut() else { return };
        tab.diff_selected_lines.clear();
        match tab.repo.discard_lines(path, hunk, selected) {
            Ok(()) => self.refresh_repo(),
            Err(e) => self.set_err(format!("Discard lines failed: {}", e)),
        }
    }

    pub fn request_discard_lines(
        &mut self,
        path: String,
        hunk: Hunk,
        selected: std::collections::BTreeSet<usize>,
    ) {
        self.confirm_dialog.open_with(PendingConfirmAction::DiscardLines {
            path,
            hunk,
            selected,
        });
    }

    pub fn add_to_gitignore(&mut self, pattern: &str) {
        let Some(tab) = self.active_tab() else { return };
        match tab.repo.add_to_gitignore(&[pattern]) {
            Ok(0) => self.set_ok(format!("'{}' is already in .gitignore", pattern)),
            Ok(_) => {
                self.refresh_repo();
                self.set_ok(format!("Added '{}' to .gitignore", pattern));
            }
            Err(e) => self.set_err(format!("Failed to update .gitignore: {}", e)),
        }
    }

    pub fn stash_save_with_flags(&mut self, msg: Option<&str>, include_untracked: bool) {
        let Some(tab) = self.active_tab_mut() else { return };
        match tab.repo.stash_save_with_flags(msg, include_untracked) {
            Ok(_) => {
                self.refresh_repo();
                self.set_ok("Saved changes to stash");
            }
            Err(e) => self.set_err(format!("Stash save failed: {}", e)),
        }
    }

    pub fn stash_apply(&mut self, index: usize) {
        let Some(tab) = self.active_tab_mut() else { return };
        match tab.repo.stash_apply(index) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Applied stash@{{{}}}", index));
            }
            Err(e) => self.set_err(format!("Stash apply failed: {}", e)),
        }
    }

    pub fn stash_pop(&mut self, index: usize) {
        let Some(tab) = self.active_tab_mut() else { return };
        match tab.repo.stash_pop(index) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Popped stash@{{{}}}", index));
            }
            Err(e) => self.set_err(format!("Stash pop failed: {}", e)),
        }
    }

    pub fn request_merge_branch(&mut self, branch_name: String, ff_only: bool, no_ff: bool) {
        if self.settings.prompts.merge {
            self.confirm_dialog.open_with(PendingConfirmAction::MergeBranch {
                name: branch_name,
                ff_only,
                no_ff,
            });
        } else {
            self.merge_branch(&branch_name, ff_only, no_ff);
        }
    }

    pub fn request_cherry_pick_commit(&mut self, oid: Oid) {
        if self.settings.prompts.cherry_pick {
            self.confirm_dialog
                .open_with(PendingConfirmAction::CherryPickCommit(oid));
        } else {
            self.cherry_pick_commit(oid);
        }
    }

    pub fn request_revert_commit(&mut self, oid: Oid) {
        if self.settings.prompts.revert {
            self.confirm_dialog
                .open_with(PendingConfirmAction::RevertCommit(oid));
        } else {
            self.revert_commit(oid);
        }
    }

    pub fn request_reset_to_commit(&mut self, oid: Oid, kind: git2::ResetType) {
        if kind == git2::ResetType::Hard {
            self.confirm_dialog
                .open_with(PendingConfirmAction::ResetHard(oid));
        } else {
            self.reset_to_commit(oid, kind);
        }
    }

    pub fn request_delete_remote(&mut self, name: String) {
        self.confirm_dialog
            .open_with(PendingConfirmAction::DeleteRemote(name));
    }

    pub fn request_stage_files(&mut self, paths: Vec<String>) {
        if self.settings.prompts.stage_large_files {
            const LARGE_BYTES: u64 = 2 * 1024 * 1024;
            if let Some(wd) = self.active_tab().and_then(|t| t.repo.workdir()) {
                let max_bytes = paths
                    .iter()
                    .filter_map(|p| std::fs::metadata(wd.join(p)).ok().map(|m| m.len()))
                    .max()
                    .unwrap_or(0);
                if max_bytes >= LARGE_BYTES {
                    self.confirm_dialog
                        .open_with(PendingConfirmAction::StageLargeFiles(paths, max_bytes));
                    return;
                }
            }
        }
        let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
        self.stage_files(&refs);
    }

    pub fn request_discard_files(&mut self, paths: Vec<String>, remove_untracked: bool) {
        self.confirm_dialog.open_with(PendingConfirmAction::DiscardFiles {
            paths,
            remove_untracked,
        });
    }

    pub fn request_discard_hunk(&mut self, path: String, hunk: Hunk) {
        self.confirm_dialog
            .open_with(PendingConfirmAction::DiscardHunk { path, hunk });
    }

    pub fn request_stash_drop(&mut self, index: usize) {
        self.confirm_dialog
            .open_with(PendingConfirmAction::StashDrop(index));
    }

    pub fn execute_confirmed(&mut self, action: PendingConfirmAction) {
        match action {
            PendingConfirmAction::DiscardFiles {
                paths,
                remove_untracked,
            } => {
                let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
                self.discard_files(&refs, remove_untracked);
            }
            PendingConfirmAction::DiscardHunk { path, hunk } => self.discard_hunk(&path, &hunk),
            PendingConfirmAction::DiscardLines {
                path,
                hunk,
                selected,
            } => self.discard_lines(&path, &hunk, &selected),
            PendingConfirmAction::StageLargeFiles(paths, _) => {
                let refs: Vec<&str> = paths.iter().map(|s| s.as_str()).collect();
                self.stage_files(&refs);
            }
            PendingConfirmAction::ResetHard(oid) => {
                self.reset_to_commit(oid, git2::ResetType::Hard);
            }
            PendingConfirmAction::StashDrop(index) => self.stash_drop(index),
            PendingConfirmAction::DeleteRemote(name) => self.delete_remote(&name),
            PendingConfirmAction::MergeBranch {
                name,
                ff_only,
                no_ff,
            } => self.merge_branch(&name, ff_only, no_ff),
            PendingConfirmAction::RevertCommit(oid) => self.revert_commit(oid),
            PendingConfirmAction::CherryPickCommit(oid) => self.cherry_pick_commit(oid),
            PendingConfirmAction::ForcePushWithLease { remote } => {
                self.start_push_with_auth(remote, true, false, None);
            }
        }
    }

    pub fn stash_drop(&mut self, index: usize) {
        let Some(tab) = self.active_tab_mut() else { return };
        match tab.repo.stash_drop(index) {
            Ok(()) => {
                self.refresh_repo();
                self.set_ok(format!("Dropped stash@{{{}}}", index));
            }
            Err(e) => self.set_err(format!("Stash drop failed: {}", e)),
        }
    }

    /// Poll file system watchers across all open repository tabs.
    pub fn poll_watcher(&mut self) {
        for tab in &mut self.tabs {
            if let Some(ref watcher) = tab.watcher {
                if watcher.has_changes() {
                    tab.fs_changes_detected = true;
                }
            }
        }
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            let path = file.path();
            let target_dir = if path.is_dir() {
                path.to_path_buf()
            } else if let Some(parent) = path.parent() {
                parent.to_path_buf()
            } else {
                continue;
            };
            if let Ok(repo) = git2::Repository::discover(&target_dir) {
                let open_target = repo.workdir().unwrap_or_else(|| repo.path()).to_path_buf();
                self.open_repo(&open_target.to_string_lossy());
            } else {
                self.open_repo(&target_dir.to_string_lossy());
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        self.handle_dropped_files(ctx);

        let ctrl_t = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::T));
        if ctrl_t {
            self.show_launcher = !self.show_launcher && !self.tabs.is_empty();
        }

        if let Some(tab_idx) = self.visible_tab_index() {
            let ctrl_w = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::W));
            if ctrl_w {
                self.close_tab(tab_idx);
                return;
            }
        }

        let (ctrl_b, ctrl_j, ctrl_g) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::B),
                i.modifiers.command && i.key_pressed(egui::Key::J),
                i.modifiers.command && i.key_pressed(egui::Key::G),
            )
        });
        if ctrl_b {
            self.show_sidebar = !self.show_sidebar;
        }
        if ctrl_j {
            self.show_bottom_panel = !self.show_bottom_panel;
            if !self.show_bottom_panel && !self.show_top_panel {
                self.show_top_panel = true;
            }
        }
        if ctrl_g {
            self.show_commit_graph = !self.show_commit_graph;
        }

        if self.tabs.len() > 1 {
            let cycle = ctx.input(|i| {
                if i.modifiers.ctrl && i.key_pressed(egui::Key::Tab) {
                    if i.modifiers.shift { Some(-1isize) } else { Some(1isize) }
                } else {
                    None
                }
            });
            if let Some(step) = cycle {
                let len = self.tabs.len() as isize;
                let cur = self.active_tab.unwrap_or(0) as isize;
                let next = (cur + step).rem_euclid(len) as usize;
                self.switch_tab(next);
                return;
            }
        }

        let Some(tab_idx) = self.visible_tab_index() else {
            return;
        };

        let ctrl_f = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::F));
        if ctrl_f {
            self.tabs[tab_idx].show_search = !self.tabs[tab_idx].show_search;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.refresh_repo();
        }
        if !ctx.egui_wants_keyboard_input() {
            let down = ctx.input(|i| i.key_pressed(egui::Key::ArrowDown));
            let up = ctx.input(|i| i.key_pressed(egui::Key::ArrowUp));
            let tab = &mut self.tabs[tab_idx];
            if (down || up) && !tab.snapshot.commits.is_empty() {
                let next_idx = match tab.inspector {
                    InspectorTarget::Commit(oid) => {
                        let cur = tab.snapshot.commit_index_by_oid.get(&oid).copied().unwrap_or(0);
                        if down {
                            (cur + 1).min(tab.snapshot.commits.len() - 1)
                        } else {
                            cur.saturating_sub(1)
                        }
                    }
                    _ => 0,
                };
                let target_oid = tab.snapshot.commits[next_idx].id();
                tab.select_commit(target_oid);
            }
        }
    }

    // GitHub / GitLab hosting actions

    pub fn active_repo_host(&self) -> Option<RemoteHostRepo> {
        let tab = self.visible_tab_index().and_then(|i| self.tabs.get(i))?;
        let accounts = self.accounts.accounts();
        if let Some(active) = tab
            .snapshot
            .remotes
            .iter()
            .find(|r| r.name == tab.snapshot.active_remote)
        {
            if let Some(h) = host::parse_remote_host(&active.name, &active.url, accounts) {
                return Some(h);
            }
        }
        if let Some(origin) = tab.snapshot.remotes.iter().find(|r| r.name == "origin") {
            if let Some(h) = host::parse_remote_host(&origin.name, &origin.url, accounts) {
                return Some(h);
            }
        }
        tab.snapshot
            .remotes
            .iter()
            .find_map(|r| host::parse_remote_host(&r.name, &r.url, accounts))
    }

    pub fn active_branch_name(&self) -> Option<String> {
        let tab = self.visible_tab_index().and_then(|i| self.tabs.get(i))?;
        if tab.snapshot.is_detached {
            return None;
        }
        tab.snapshot.head.as_ref().map(|h| h.short_name.clone())
    }

    pub fn default_target_branch(&self) -> String {
        if let Some(tab) = self.visible_tab_index().and_then(|i| self.tabs.get(i)) {
            for candidate in ["main", "master"] {
                if tab.snapshot.local_branches.iter().any(|b| b.name == candidate)
                    || tab
                        .snapshot
                        .remote_branches
                        .iter()
                        .any(|b| b.name.ends_with(&format!("/{}", candidate)))
                {
                    return candidate.to_string();
                }
            }
        }
        "main".to_string()
    }

    pub fn open_accounts_settings(&mut self) {
        let repo_path = self
            .visible_tab_index()
            .map(|i| PathBuf::from(&self.tabs[i].path));
        self.settings_dialog
            .open_accounts(self.settings.clone(), repo_path.as_deref());
    }

    pub fn open_pr_dialog_list(&mut self) {
        let Some(host_repo) = self.active_repo_host() else {
            self.set_err("Active repository has no recognized GitHub/GitLab remote");
            return;
        };
        let cur_branch = self.active_branch_name();
        let target = self.default_target_branch();
        self.host_pr_dialog
            .open_list(host_repo.clone(), cur_branch.as_deref(), &target);
        if self.host_pr_dialog.prs.is_empty() && !self.host_pr_dialog.busy {
            let filter = self.host_pr_dialog.filter;
            self.handle_host_pr_action(HostPrAction::Refresh { host_repo, filter });
        }
    }

    pub fn open_pr_dialog_create(&mut self, source_branch: Option<String>) {
        let Some(host_repo) = self.active_repo_host() else {
            self.set_err("Active repository has no recognized GitHub/GitLab remote");
            return;
        };
        let head = source_branch
            .or_else(|| self.active_branch_name())
            .unwrap_or_default();
        let target = self.default_target_branch();
        self.host_pr_dialog.open_create(host_repo, head, target);
    }

    pub fn open_publish_repo_dialog(&mut self) {
        let default_name = self
            .visible_tab_index()
            .and_then(|i| self.tabs.get(i))
            .map(|t| t.display_name.clone())
            .unwrap_or_default();
        let acct_id = self.accounts.accounts().first().map(|a| a.id.clone());
        self.create_repo_dialog
            .open_new(&default_name, true, acct_id);
    }

    pub fn handle_account_panel_action(&mut self, action: AccountPanelAction) {
        match action {
            AccountPanelAction::VerifyAndConnect {
                kind,
                host_url,
                token,
                prefer_ssh,
                sync_git_credentials,
            } => {
                self.settings_dialog.host_panel.busy = true;
                self.settings_dialog.host_panel.status = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let norm_url = host::normalize_web_base(&kind, &host_url);
                    let outcome = match host::verify_account(kind, &norm_url, &token) {
                        Ok(user) => HostApiOutcome::AccountVerified {
                            kind,
                            host_url: norm_url,
                            token: token.trim().to_string(),
                            user,
                            prefer_ssh,
                            sync_git_credentials,
                        },
                        Err(e) => HostApiOutcome::Error {
                            context: "Verify account".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::SettingsAccount, outcome));
                });
            }
            AccountPanelAction::TestConnection(account_id) => {
                let Some(acc) = self.accounts.find_by_id(&account_id).cloned() else {
                    return;
                };
                let token = self
                    .accounts
                    .token_for(&account_id)
                    .unwrap_or("")
                    .to_string();
                self.settings_dialog.host_panel.busy = true;
                self.settings_dialog.host_panel.status = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let outcome = match host::verify_account(acc.kind, &acc.url, &token) {
                        Ok(user) => HostApiOutcome::AccountTested { account_id, user },
                        Err(e) => HostApiOutcome::Error {
                            context: "Test connection".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::SettingsAccount, outcome));
                });
            }
            AccountPanelAction::SetPrefs {
                account_id,
                prefer_ssh,
                sync_git_credentials,
            } => {
                if let Err(e) =
                    self.accounts
                        .set_preferences(&account_id, prefer_ssh, sync_git_credentials)
                {
                    self.settings_dialog.host_panel.status =
                        Some((format!("Failed to save account preferences: {}", e), true));
                }
            }
            AccountPanelAction::Disconnect(account_id) => {
                let _ = self.accounts.remove(&account_id);
                self.host_repo_cache.repos_by_account.remove(&account_id);
                self.settings_dialog.host_panel.status =
                    Some(("Account disconnected".to_string(), false));
            }
            AccountPanelAction::OpenCloneBrowser(account_id) => {
                self.settings_dialog.open = false;
                self.clone_dialog
                    .open_for_account(Some(account_id), &mut self.host_repo_cache);
            }
        }
    }

    pub fn handle_clone_dialog_action(&mut self, action: CloneDialogAction) {
        match action {
            CloneDialogAction::Clone { url, dest, bare } => {
                self.clone_dialog.error = None;
                self.start_clone(url, PathBuf::from(dest), bare);
            }
            CloneDialogAction::FetchRepos { account_id, search } => {
                let Some(acc) = self.accounts.find_by_id(&account_id).cloned() else {
                    return;
                };
                let token = self
                    .accounts
                    .token_for(&account_id)
                    .unwrap_or("")
                    .to_string();
                self.host_repo_cache.loading = true;
                self.host_repo_cache.error = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let outcome = match host::list_repositories(&acc, &token, &search) {
                        Ok(repos) => HostApiOutcome::ReposLoaded { account_id, repos },
                        Err(e) => HostApiOutcome::Error {
                            context: "Load repositories".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::CloneRepos, outcome));
                });
            }
            CloneDialogAction::OpenAccountsSettings => {
                self.clone_dialog.open = false;
                self.open_accounts_settings();
            }
            CloneDialogAction::OpenCreateRepo(acct_id) => {
                self.create_repo_dialog.open_new("", false, acct_id);
            }
        }
    }

    pub fn handle_host_pr_action(&mut self, action: HostPrAction) {
        match action {
            HostPrAction::Refresh { host_repo, filter } => {
                let token = self
                    .accounts
                    .find_for_host(&host_repo.host)
                    .and_then(|a| self.accounts.token_for(&a.id))
                    .unwrap_or("")
                    .to_string();
                self.host_pr_dialog.busy = true;
                self.host_pr_dialog.status = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let outcome = match host::list_pull_requests(&host_repo, &token, filter) {
                        Ok(prs) => HostApiOutcome::PullRequestsLoaded {
                            owner_repo: host_repo.owner_repo,
                            prs,
                        },
                        Err(e) => HostApiOutcome::Error {
                            context: "Load PR/MR list".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::PullRequests, outcome));
                });
            }
            HostPrAction::CheckoutPr { host_repo, pr } => {
                let (local_branch, _) = host_repo.pr_fetch_refspec(pr.number, &pr.head_ref);
                let remote_ref = host_repo.pr_remote_ref(pr.number);
                self.start_checkout_pr(host_repo.remote_name, remote_ref, local_branch);
            }
            HostPrAction::CreatePr { host_repo, req } => {
                let Some(token) = self
                    .accounts
                    .find_for_host(&host_repo.host)
                    .and_then(|a| self.accounts.token_for(&a.id))
                    .map(str::to_string)
                else {
                    self.host_pr_dialog.status = Some((
                        format!("Connect a {} account in Settings -> Accounts first", host_repo.kind.name()),
                        true,
                    ));
                    return;
                };
                self.host_pr_dialog.busy = true;
                self.host_pr_dialog.status = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let outcome = match host::create_pull_request(&host_repo, &token, &req) {
                        Ok(pr) => HostApiOutcome::PullRequestCreated {
                            owner_repo: host_repo.owner_repo,
                            pr,
                        },
                        Err(e) => HostApiOutcome::Error {
                            context: "Create PR/MR".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::PullRequests, outcome));
                });
            }
            HostPrAction::OpenAccountsSettings => {
                self.host_pr_dialog.open = false;
                self.open_accounts_settings();
            }
        }
    }

    pub fn handle_create_repo_action(&mut self, action: CreateRemoteRepoAction) {
        match action {
            CreateRemoteRepoAction::Submit {
                account_id,
                req,
                remote_name,
                push_after_create,
            } => {
                let Some(acc) = self.accounts.find_by_id(&account_id).cloned() else {
                    return;
                };
                let Some(token) = self.accounts.token_for(&account_id).map(str::to_string) else {
                    self.create_repo_dialog.error =
                        Some("Missing account token — reconnect account in Settings".to_string());
                    return;
                };
                let repo_path = if push_after_create {
                    self.visible_tab_index()
                        .and_then(|i| self.tabs.get(i))
                        .map(|t| PathBuf::from(&t.path))
                } else {
                    None
                };
                self.create_repo_dialog.busy = true;
                self.create_repo_dialog.error = None;
                let tx = self.host_api_tx.clone();
                std::thread::spawn(move || {
                    let outcome = match host::create_repository(&acc, &token, &req) {
                        Ok(repo) => HostApiOutcome::RepositoryCreated {
                            account_id,
                            repo,
                            remote_name,
                            push_after_create,
                            repo_path,
                        },
                        Err(e) => HostApiOutcome::Error {
                            context: "Create repository".to_string(),
                            message: e,
                        },
                    };
                    let _ = tx.send((HostApiContext::CreateRepo, outcome));
                });
            }
            CreateRemoteRepoAction::OpenAccountsSettings => {
                self.create_repo_dialog.open = false;
                self.open_accounts_settings();
            }
        }
    }

    pub fn handle_ssh_upload_request(&mut self, req: UploadSshKeyRequest) {
        let Some(acc) = self.accounts.find_by_id(&req.account_id).cloned() else {
            return;
        };
        let Some(token) = self.accounts.token_for(&req.account_id).map(str::to_string) else {
            self.ssh_dialog.error = Some("Missing token for selected account".to_string());
            return;
        };
        self.ssh_dialog.error = None;
        self.ssh_dialog.success = Some(format!("Uploading public key to {}…", acc.label()));
        let tx = self.host_api_tx.clone();
        std::thread::spawn(move || {
            let outcome = match host::upload_ssh_key(&acc, &token, &req.title, &req.public_key) {
                Ok(()) => HostApiOutcome::SshKeyUploaded {
                    account_label: acc.label(),
                    key_title: req.title,
                },
                Err(e) => HostApiOutcome::Error {
                    context: "Upload SSH key".to_string(),
                    message: e,
                },
            };
            let _ = tx.send((HostApiContext::SshKeyUpload, outcome));
        });
    }

    fn poll_host_api_tasks(&mut self, ctx: &egui::Context) {
        while let Ok((api_ctx, outcome)) = self.host_api_rx.try_recv() {
            match outcome {
                HostApiOutcome::AccountVerified {
                    kind,
                    host_url,
                    token,
                    user,
                    prefer_ssh,
                    sync_git_credentials,
                } => {
                    self.settings_dialog.host_panel.busy = false;
                    let mut acc = Account::with_url(kind, &user.username, &host_url);
                    acc.display_name = user.display_name.clone();
                    acc.email = user.email.clone();
                    acc.web_url = user.web_url.clone();
                    acc.prefer_ssh = prefer_ssh;
                    acc.sync_git_credentials = sync_git_credentials;
                    match self.accounts.upsert_account(acc, &token) {
                        Ok(id) => {
                            self.settings_dialog.host_panel.token.clear();
                            self.host_repo_cache.repos_by_account.remove(&id);
                            self.settings_dialog.host_panel.status = Some((
                                format!("Connected {} account @{}", kind.name(), user.username),
                                false,
                            ));
                            self.set_ok(format!(
                                "Connected {} account @{}",
                                kind.name(),
                                user.username
                            ));
                        }
                        Err(e) => {
                            self.settings_dialog.host_panel.status =
                                Some((format!("Failed to save account: {}", e), true));
                        }
                    }
                }
                HostApiOutcome::AccountTested { account_id, user } => {
                    self.settings_dialog.host_panel.busy = false;
                    if let Some(mut acc) = self.accounts.find_by_id(&account_id).cloned() {
                        acc.username = user.username.clone();
                        acc.display_name = user.display_name.clone();
                        acc.email = user.email.clone();
                        acc.web_url = user.web_url.clone();
                        let tok = self
                            .accounts
                            .token_for(&account_id)
                            .unwrap_or("")
                            .to_string();
                        let _ = self.accounts.upsert_account(acc, &tok);
                    }
                    self.settings_dialog.host_panel.status =
                        Some((format!("Connection verified as @{}", user.username), false));
                }
                HostApiOutcome::ReposLoaded { account_id, repos } => {
                    self.host_repo_cache.loading = false;
                    self.host_repo_cache.error = None;
                    let count = repos.len();
                    self.host_repo_cache
                        .repos_by_account
                        .insert(account_id, repos);
                    self.activity_log
                        .add(LogEntry::info(&format!("Loaded {} remote repositories", count)));
                }
                HostApiOutcome::PullRequestsLoaded { owner_repo, prs } => {
                    self.host_pr_dialog.busy = false;
                    let count = prs.len();
                    self.host_pr_dialog.prs = prs;
                    if self
                        .host_pr_dialog
                        .selected_number
                        .is_none_or(|n| !self.host_pr_dialog.prs.iter().any(|p| p.number == n))
                    {
                        self.host_pr_dialog.selected_number =
                            self.host_pr_dialog.prs.first().map(|p| p.number);
                    }
                    self.host_pr_dialog.status = Some((
                        format!("Loaded {} item(s) for {}", count, owner_repo),
                        false,
                    ));
                }
                HostApiOutcome::PullRequestCreated { owner_repo, pr } => {
                    self.host_pr_dialog.busy = false;
                    let num = pr.number;
                    let url = pr.web_url.clone();
                    self.host_pr_dialog.create_title.clear();
                    self.host_pr_dialog.create_body.clear();
                    self.host_pr_dialog.prs.insert(0, pr);
                    self.host_pr_dialog.selected_number = Some(num);
                    self.host_pr_dialog.active_tab = crate::dialogs::host::HostPrTab::List;
                    self.host_pr_dialog.status =
                        Some((format!("Created #{} on {} ({})", num, owner_repo, url), false));
                    self.set_ok(format!("Created #{} on {}", num, owner_repo));
                }
                HostApiOutcome::RepositoryCreated {
                    account_id,
                    repo,
                    remote_name,
                    push_after_create,
                    repo_path,
                } => {
                    self.create_repo_dialog.busy = false;
                    self.create_repo_dialog.open = false;
                    self.host_repo_cache.repos_by_account.remove(&account_id);

                    let acc = self.accounts.find_by_id(&account_id).cloned();
                    let prefer_ssh = acc.as_ref().map(|a| a.prefer_ssh).unwrap_or(true);
                    let clone_url = repo.preferred_clone_url(prefer_ssh).to_string();

                    if self.clone_dialog.open {
                        self.clone_dialog.selected_repo_full_name = Some(repo.full_name.clone());
                        self.clone_dialog.url = clone_url.clone();
                        if !self.clone_dialog.base_dir.trim().is_empty() {
                            self.clone_dialog.path = PathBuf::from(self.clone_dialog.base_dir.trim())
                                .join(&repo.name)
                                .display()
                                .to_string();
                        }
                    }

                    if push_after_create {
                        if let Some(target_path) = repo_path {
                            let target_c = canon_path(&target_path);
                            if let Some(tab_idx) = self
                                .tabs
                                .iter()
                                .position(|t| canon_path(Path::new(&t.path)) == target_c)
                            {
                                let rname = if remote_name.trim().is_empty() {
                                    "origin"
                                } else {
                                    remote_name.trim()
                                };
                                let res = if self.tabs[tab_idx]
                                    .snapshot
                                    .remotes
                                    .iter()
                                    .any(|r| r.name == rname)
                                {
                                    crate::git::remote::Remote::set_url(
                                        self.tabs[tab_idx].repo.inner(),
                                        rname,
                                        &clone_url,
                                    )
                                } else {
                                    crate::git::remote::Remote::add(
                                        self.tabs[tab_idx].repo.inner(),
                                        rname,
                                        &clone_url,
                                    )
                                    .map(|_| ())
                                };
                                match res {
                                    Ok(()) => {
                                        let settings = self.settings.clone();
                                        self.tabs[tab_idx].refresh(&settings);
                                        self.tabs[tab_idx].snapshot.active_remote =
                                            rname.to_string();
                                        self.active_tab = Some(tab_idx);
                                        let auth = if !prefer_ssh {
                                            acc.and_then(|a| {
                                                self.accounts
                                                    .token_for(&a.id)
                                                    .map(|t| (a.git_username(), t.to_string()))
                                            })
                                        } else {
                                            None
                                        };
                                        self.start_push_with_auth(
                                            rname.to_string(),
                                            false,
                                            false,
                                            auth,
                                        );
                                        self.set_ok(format!(
                                            "Created '{}' and pushing to '{}'",
                                            repo.full_name, rname
                                        ));
                                    }
                                    Err(e) => {
                                        self.set_err(format!(
                                            "Created '{}' on host, but setting remote '{}' failed: {}",
                                            repo.full_name, rname, e
                                        ));
                                    }
                                }
                            }
                        }
                    } else {
                        self.set_ok(format!("Created repository '{}'", repo.full_name));
                    }
                }
                HostApiOutcome::SshKeyUploaded {
                    account_label,
                    key_title,
                } => {
                    self.ssh_dialog.error = None;
                    let msg = format!("Uploaded SSH key '{}' to {}", key_title, account_label);
                    self.ssh_dialog.success = Some(msg.clone());
                    self.set_ok(msg);
                }
                HostApiOutcome::Error { context, message } => {
                    self.activity_log
                        .add(LogEntry::error(&format!("{}: {}", context, message)));
                    match api_ctx {
                        HostApiContext::SettingsAccount => {
                            self.settings_dialog.host_panel.busy = false;
                            self.settings_dialog.host_panel.status = Some((message, true));
                        }
                        HostApiContext::CloneRepos => {
                            self.host_repo_cache.loading = false;
                            self.host_repo_cache.error = Some(message);
                        }
                        HostApiContext::PullRequests => {
                            self.host_pr_dialog.busy = false;
                            self.host_pr_dialog.status = Some((message, true));
                        }
                        HostApiContext::CreateRepo => {
                            self.create_repo_dialog.busy = false;
                            self.create_repo_dialog.error = Some(message);
                        }
                        HostApiContext::SshKeyUpload => {
                            self.ssh_dialog.success = None;
                            self.ssh_dialog.error = Some(message);
                        }
                    }
                }
            }
        }

        if self.settings_dialog.host_panel.busy
            || self.host_repo_cache.loading
            || self.host_pr_dialog.busy
            || self.create_repo_dialog.busy
        {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }
}

impl eframe::App for GitClientApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_watcher();
        self.poll_async_task(&ctx);
        self.poll_host_api_tasks(&ctx);
        self.poll_status_notices(&ctx);
        self.handle_shortcuts(&ctx);
        ui::render(self, ui);
        self.capture_viewport_and_flush_layout(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.sync_layout_into_settings();
        self.save_settings();
    }
}

fn canon_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn is_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn launch_in_external_editor(target: &Path, probe_gui_editors: bool) -> std::io::Result<std::process::Child> {
    let editor = std::env::var("VISUAL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var("EDITOR").ok().filter(|v| !v.trim().is_empty()));

    if let Some(cmd_str) = editor {
        let mut parts = cmd_str.split_whitespace();
        if let Some(bin) = parts.next() {
            let mut cmd = std::process::Command::new(bin);
            cmd.args(parts).arg(target);
            return cmd.spawn();
        }
    }

    if probe_gui_editors {
        for candidate in ["bm_codium", "codium", "code", "zed", "subl"] {
            if let Ok(child) = std::process::Command::new(candidate).arg(target).spawn() {
                return Ok(child);
            }
        }
    }

    open_with_os(target)
}

fn open_with_os(path: &Path) -> std::io::Result<std::process::Child> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(path).spawn()
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        std::process::Command::new("xdg-open").arg(path).spawn()
    }
}

fn looks_like_http_auth_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("auth")
        || lower.contains("credential")
        || lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("username")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::signature::Signature;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempAppTestDir(PathBuf);
    impl TempAppTestDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_client_app_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempAppTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn init_sample_repo(dir: &Path) -> String {
        let repo = Repository::init(dir, false).unwrap();
        let path = repo.workdir().unwrap().to_path_buf();
        std::fs::write(path.join("README.md"), "hello\n").unwrap();
        repo.stage(&["README.md"]).unwrap();
        let sig = Signature::now("Tester", "tester@example.com");
        repo.commit("Initial commit", &sig, &sig).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn multi_repo_tabs_dedup_close_and_session_restore() {
        let tmp = TempAppTestDir::new("tabs");
        let r1 = init_sample_repo(&tmp.0.join("repo-one"));
        let r2 = init_sample_repo(&tmp.0.join("repo-two"));

        let mut settings = Settings::default();
        settings.reopen_last_repos = true;
        settings.last_open_repos = vec![r1.clone(), r2.clone()];
        settings.last_active_repo = 1;

        let recent = RecentRepositories::new_with_path(tmp.0.join("recent.json"));
        let ws = WorkspaceStore::new_with_path(tmp.0.join("workspaces.json"));

        let mut app = GitClientApp::init_with_stores(settings, recent, ws, None, false);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab, Some(1));
        assert_eq!(app.tabs[0].display_name, "repo-one");
        assert_eq!(app.tabs[1].display_name, "repo-two");

        // Opening an already-open repo switches to its tab without duplicating it.
        app.open_repo(&r1);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab, Some(0));

        // Saving open tabs as a workspace and re-opening it works cleanly.
        app.save_open_tabs_as_workspace("FullStack");
        assert_eq!(
            app.workspaces.find("FullStack").unwrap().repo_paths.len(),
            2
        );

        app.close_tab(0);
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].display_name, "repo-two");
        assert_eq!(app.active_tab, Some(0));

        app.open_workspace("FullStack");
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.settings.active_workspace.as_deref(), Some("FullStack"));

        app.close_all_tabs();
        assert!(app.tabs.is_empty());
        assert_eq!(app.active_tab, None);
    }

    #[test]
    fn startup_skips_restore_when_disabled() {
        let tmp = TempAppTestDir::new("no_restore");
        let r1 = init_sample_repo(&tmp.0.join("repo-a"));

        let mut settings = Settings::default();
        settings.reopen_last_repos = false;
        settings.last_open_repos = vec![r1];

        let recent = RecentRepositories::new_with_path(tmp.0.join("recent.json"));
        let ws = WorkspaceStore::new_with_path(tmp.0.join("workspaces.json"));

        let app = GitClientApp::init_with_stores(settings, recent, ws, None, false);
        assert!(app.tabs.is_empty());
        assert_eq!(app.active_tab, None);
    }
}
