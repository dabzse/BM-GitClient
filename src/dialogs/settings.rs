// BM::GitClient — Settings dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::host::{render_accounts_manager_ui, AccountPanelAction, HostAccountsPanelState};
use crate::conf::fonts::{
    discover_system_fonts, FontSettings, SystemFontEntry, BUILTIN_FONT_LABEL,
};
use crate::conf::portable;
use crate::conf::settings::{FileViewMode, Settings, WindowButtonPosition};
use crate::git::config::{self, GitConfigProfile};
use crate::git::lfs::Lfs;
use crate::host::AccountManager;
use std::path::{Path, PathBuf};

/// Active section tab inside [`SettingsDialog`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SettingsTab {
    #[default]
    General,
    Git,
    Accounts,
    Fonts,
    Diff,
    Prompts,
    Portable,
}

impl SettingsTab {
    const ALL: [Self; 7] = [
        Self::General,
        Self::Git,
        Self::Accounts,
        Self::Fonts,
        Self::Diff,
        Self::Prompts,
        Self::Portable,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Git => "Git",
            Self::Accounts => "Accounts",
            Self::Fonts => "Fonts",
            Self::Diff => "Diff",
            Self::Prompts => "Prompts",
            Self::Portable => "Portable",
        }
    }
}

struct LfsUiInfo {
    available: bool,
    initialized: bool,
    tracked: Vec<String>,
}

pub struct SettingsDialog {
    pub open: bool,
    pub settings: Settings,
    pub active_tab: SettingsTab,
    pub git_profile: GitConfigProfile,
    git_dirty: bool,
    active_repo_path: Option<PathBuf>,
    lfs_info: Option<LfsUiInfo>,
    cached_fonts: Option<Vec<SystemFontEntry>>,
    status_note: Option<(String, bool)>,
    pub host_panel: HostAccountsPanelState,
}

impl SettingsDialog {
    pub fn new(settings: Settings) -> Self {
        Self {
            open: false,
            settings,
            active_tab: SettingsTab::General,
            git_profile: GitConfigProfile::default(),
            git_dirty: false,
            active_repo_path: None,
            lfs_info: None,
            cached_fonts: None,
            status_note: None,
            host_panel: HostAccountsPanelState::default(),
        }
    }

    pub fn open_with(&mut self, settings: Settings, active_repo_path: Option<&Path>) {
        self.settings = settings;
        self.active_repo_path = active_repo_path.map(Path::to_path_buf);
        self.git_profile = config::load_profile(active_repo_path);
        self.git_dirty = false;
        self.lfs_info = active_repo_path.map(|wd| {
            let available = Lfs::is_available();
            let initialized = available && Lfs::is_initialized(wd);
            let tracked = if initialized {
                Lfs::tracked(wd).unwrap_or_default()
            } else {
                Vec::new()
            };
            LfsUiInfo {
                available,
                initialized,
                tracked,
            }
        });
        self.status_note = None;
        self.host_panel.status = None;
        self.open = true;
    }

    pub fn open_accounts(&mut self, settings: Settings, active_repo_path: Option<&Path>) {
        self.open_with(settings, active_repo_path);
        self.active_tab = SettingsTab::Accounts;
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        accounts: &AccountManager,
    ) -> (bool, Option<AccountPanelAction>) {
        if !self.open {
            return (false, None);
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            return (false, None);
        }
        if self.cached_fonts.is_none() {
            self.cached_fonts = Some(discover_system_fonts());
        }

        let mut saved = false;
        let mut account_action = None;
        let mut still_open = self.open;
        let mut close_clicked = false;
        egui::Window::new("Settings")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(600.0)
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for tab in SettingsTab::ALL {
                        let selected = self.active_tab == tab;
                        let text = if selected {
                            egui::RichText::new(tab.label()).strong()
                        } else {
                            egui::RichText::new(tab.label())
                        };
                        if ui.selectable_label(selected, text).clicked() {
                            self.active_tab = tab;
                        }
                    }
                });
                ui.separator();
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .id_salt(("settings_tab_scroll", self.active_tab))
                    .max_height(410.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_height(260.0);
                        match self.active_tab {
                            SettingsTab::General => self.render_general_tab(ui),
                            SettingsTab::Git => self.render_git_tab(ui),
                            SettingsTab::Accounts => {
                                account_action =
                                    render_accounts_manager_ui(ui, accounts, &mut self.host_panel);
                            }
                            SettingsTab::Fonts => {
                                let available = self.cached_fonts.as_deref().unwrap_or(&[]);
                                render_fonts_tab(ui, &mut self.settings, available);
                            }
                            SettingsTab::Diff => self.render_diff_tab(ui),
                            SettingsTab::Prompts => self.render_prompts_tab(ui),
                            SettingsTab::Portable => {
                                render_portable_tab(ui, &mut self.settings, &mut self.status_note);
                            }
                        }
                    });

                if let Some((ref msg, is_err)) = self.status_note {
                    ui.add_space(4.0);
                    ui.colored_label(
                        if is_err {
                            egui::Color32::from_rgb(245, 110, 110)
                        } else {
                            egui::Color32::from_rgb(100, 200, 115)
                        },
                        msg,
                    );
                }

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        if self.git_dirty {
                            match config::save_profile(
                                &self.git_profile,
                                self.active_repo_path.as_deref(),
                            ) {
                                Ok(()) => {
                                    self.git_dirty = false;
                                }
                                Err(e) => {
                                    self.status_note =
                                        Some((format!("Git config save failed: {}", e), true));
                                    return;
                                }
                            }
                        }
                        saved = true;
                        close_clicked = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        self.open = still_open && !close_clicked;
        (saved, account_action)
    }

    fn render_git_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Git Identity & Preferences");
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new("Global (~/.gitconfig)")
                .strong()
                .size(12.0),
        );
        ui.add_space(3.0);

        egui::Grid::new("git_global_config_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("User name:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.git_profile.user_name)
                            .desired_width(280.0)
                            .hint_text("Your Name"),
                    )
                    .changed()
                {
                    self.git_dirty = true;
                }
                ui.end_row();

                ui.label("User email:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.git_profile.user_email)
                            .desired_width(280.0)
                            .hint_text("you@example.com"),
                    )
                    .changed()
                {
                    self.git_dirty = true;
                }
                ui.end_row();

                ui.label("Default branch:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.git_profile.default_branch)
                            .desired_width(180.0)
                            .hint_text("main"),
                    )
                    .changed()
                {
                    self.git_dirty = true;
                }
                ui.end_row();

                ui.label("Signing key:");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.git_profile.signing_key)
                            .desired_width(280.0)
                            .hint_text("Optional GPG key ID or SSH pubkey"),
                    )
                    .changed()
                {
                    self.git_dirty = true;
                }
                ui.end_row();
            });

        ui.add_space(4.0);
        if ui
            .checkbox(&mut self.git_profile.pull_rebase, "Rebase on pull by default (pull.rebase)")
            .changed()
        {
            self.git_dirty = true;
        }
        if ui
            .checkbox(&mut self.git_profile.gpg_sign, "Sign commits by default (commit.gpgsign)")
            .changed()
        {
            self.git_dirty = true;
        }

        if let Some(ref repo_path) = self.active_repo_path.clone() {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("Active Repository Override (.git/config)")
                    .strong()
                    .size(12.0),
            );
            ui.add_space(3.0);

            egui::Grid::new("git_local_config_grid")
                .num_columns(2)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Repo user.name:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.git_profile.local_user_name)
                                .desired_width(280.0)
                                .hint_text("(inherit global)"),
                        )
                        .changed()
                    {
                        self.git_dirty = true;
                    }
                    ui.end_row();

                    ui.label("Repo user.email:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.git_profile.local_user_email)
                                .desired_width(280.0)
                                .hint_text("(inherit global)"),
                        )
                        .changed()
                    {
                        self.git_dirty = true;
                    }
                    ui.end_row();
                });

            let mut init_lfs_clicked = false;
            if let Some(ref lfs) = self.lfs_info {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new("Git LFS:").strong().size(12.0));
                    if !lfs.available {
                        ui.weak("git-lfs CLI not installed");
                    } else if lfs.initialized {
                        ui.colored_label(
                            egui::Color32::from_rgb(100, 200, 115),
                            format!("Active ({} tracked pattern(s))", lfs.tracked.len()),
                        );
                    } else {
                        ui.weak("Not initialized in this repository");
                        if ui.small_button("Initialize Git LFS").clicked() {
                            init_lfs_clicked = true;
                        }
                    }
                });
            }
            if init_lfs_clicked {
                match Lfs::initialize(repo_path) {
                    Ok(()) => {
                        self.status_note = Some((
                            "Git LFS initialized in repository".to_string(),
                            false,
                        ));
                        let tracked = Lfs::tracked(repo_path).unwrap_or_default();
                        self.lfs_info = Some(LfsUiInfo {
                            available: true,
                            initialized: true,
                            tracked,
                        });
                    }
                    Err(e) => {
                        self.status_note = Some((format!("Git LFS init failed: {}", e), true));
                    }
                }
            }
        }
    }

    fn render_general_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("General");
        ui.add_space(4.0);
        ui.checkbox(&mut self.settings.dark_mode, "Dark mode");
        ui.checkbox(&mut self.settings.hide_untracked, "Hide untracked files");
        ui.checkbox(
            &mut self.settings.reopen_last_repos,
            "Reopen last open repositories on startup",
        );
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Window controls:");
            ui.selectable_value(
                &mut self.settings.window_controls,
                WindowButtonPosition::Left,
                "Left",
            );
            ui.selectable_value(
                &mut self.settings.window_controls,
                WindowButtonPosition::Right,
                "Right",
            );
            ui.selectable_value(
                &mut self.settings.window_controls,
                WindowButtonPosition::System,
                "System",
            );
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Default file view:");
            ui.selectable_value(
                &mut self.settings.default_file_view,
                FileViewMode::Flat,
                "Flat List",
            );
            ui.selectable_value(
                &mut self.settings.default_file_view,
                FileViewMode::Tree,
                "Tree View",
            );
        });
    }

    fn render_diff_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Diff");
        ui.add_space(4.0);
        ui.checkbox(&mut self.settings.diff.wrap_lines, "Wrap lines");
        ui.checkbox(&mut self.settings.diff.ignore_whitespace, "Ignore whitespace");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Context lines:");
            ui.add(
                egui::DragValue::new(&mut self.settings.diff.context_lines)
                    .range(0..=20),
            );
        });
    }

    fn render_prompts_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Prompts");
        ui.add_space(4.0);
        ui.checkbox(&mut self.settings.prompts.stash, "Prompt before stash");
        ui.checkbox(&mut self.settings.prompts.merge, "Prompt before merge");
        ui.checkbox(&mut self.settings.prompts.revert, "Prompt before revert");
        ui.checkbox(
            &mut self.settings.prompts.cherry_pick,
            "Prompt before cherry-pick",
        );
        ui.checkbox(
            &mut self.settings.prompts.stage_directories,
            "Prompt to stage directories",
        );
        ui.checkbox(
            &mut self.settings.prompts.stage_large_files,
            "Prompt for large files",
        );
    }
}

fn render_fonts_tab(ui: &mut egui::Ui, settings: &mut Settings, available: &[SystemFontEntry]) {
    ui.horizontal(|ui| {
        ui.heading("Fonts");
        if ui.small_button("Reset Fonts").clicked() {
            settings.fonts = FontSettings::default();
        }
    });
    ui.add_space(4.0);
    render_font_row(
        ui,
        "ui_font_combo",
        "UI font:",
        &mut settings.fonts.ui_family,
        &mut settings.fonts.ui_font_path,
        &mut settings.fonts.ui_size,
        10.0..=22.0,
        available,
        false,
    );
    ui.add_space(4.0);
    render_font_row(
        ui,
        "mono_font_combo",
        "Code / diff font:",
        &mut settings.fonts.mono_family,
        &mut settings.fonts.mono_font_path,
        &mut settings.fonts.mono_size,
        9.0..=22.0,
        available,
        true,
    );
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("Font changes take effect immediately when you click Save.")
            .small()
            .weak(),
    );
}

fn render_portable_tab(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    status_note: &mut Option<(String, bool)>,
) {
    ui.heading("Portable Storage & Backup");
    ui.add_space(4.0);
    let loc = portable::active_location();
    let mode_badge = if loc.is_portable {
        "Portable Mode"
    } else {
        "OS User Config"
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(format!("[{}]", mode_badge))
                .strong()
                .color(if loc.is_portable {
                    egui::Color32::from_rgb(90, 205, 125)
                } else {
                    egui::Color32::from_rgb(120, 175, 245)
                }),
        );
        ui.label(
            egui::RichText::new(loc.config_dir.display().to_string())
                .small()
                .weak(),
        );
    });
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(
            "Portable mode stores settings, session tabs, workspaces, and credentials in \
             bm-git-client-data/ beside the executable when bm-git-client.portable exists \
             (or when launched with --portable / --config-dir).",
        )
        .small()
        .weak(),
    );
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button("Export Settings…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name("bm-git-settings.json")
                .save_file()
            {
                match settings.save_to(&path) {
                    Ok(()) => {
                        *status_note = Some((format!("Exported to {}", path.display()), false));
                    }
                    Err(e) => {
                        *status_note = Some((format!("Export failed: {}", e), true));
                    }
                }
            }
        }
        if ui.button("Import Settings…").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("JSON", &["json"])
                .pick_file()
            {
                if path.exists() {
                    *settings = Settings::load_from(&path);
                    *status_note = Some((
                        format!(
                            "Imported settings from {} — click Save to apply",
                            path.display()
                        ),
                        false,
                    ));
                }
            }
        }
        if !loc.is_portable
            && ui
                .button("Create Portable Folder Beside Binary")
                .on_hover_text(
                    "Creates bm-git-client.portable + bm-git-client-data/ beside the executable and copies current config files there",
                )
                .clicked()
        {
            match portable::initialize_portable_folder_beside_exe() {
                Ok(dir) => {
                    *status_note = Some((
                        format!(
                            "Portable folder ready at {} (restart app to switch active storage)",
                            dir.display()
                        ),
                        false,
                    ));
                }
                Err(e) => {
                    *status_note = Some((e, true));
                }
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_font_row(
    ui: &mut egui::Ui,
    combo_id: &str,
    title: &str,
    family: &mut String,
    font_path: &mut String,
    size: &mut f32,
    size_range: std::ops::RangeInclusive<f32>,
    available: &[SystemFontEntry],
    prefer_mono_first: bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.label(title);
        egui::ComboBox::from_id_salt(combo_id)
            .selected_text(family.as_str())
            .width(190.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(family == BUILTIN_FONT_LABEL && font_path.is_empty(), BUILTIN_FONT_LABEL)
                    .clicked()
                {
                    *family = BUILTIN_FONT_LABEL.to_string();
                    font_path.clear();
                }

                // Preferred matches (monospace or proportional) shown first, then all others.
                for entry in available.iter().filter(|e| e.is_monospace == prefer_mono_first) {
                    let is_sel = *font_path == entry.path;
                    if ui.selectable_label(is_sel, &entry.label).clicked() {
                        *family = entry.label.clone();
                        *font_path = entry.path.clone();
                    }
                }
                if available.iter().any(|e| e.is_monospace != prefer_mono_first) {
                    ui.separator();
                    for entry in available.iter().filter(|e| e.is_monospace != prefer_mono_first) {
                        let is_sel = *font_path == entry.path;
                        if ui.selectable_label(is_sel, &entry.label).clicked() {
                            *family = entry.label.clone();
                            *font_path = entry.path.clone();
                        }
                    }
                }
            });

        if ui.small_button("Browse…").on_hover_text("Choose a .ttf or .otf file").clicked() {
            if let Some(picked) = rfd::FileDialog::new()
                .add_filter("Fonts", &["ttf", "otf"])
                .pick_file()
            {
                let name = picked
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Custom Font")
                    .to_string();
                *family = name;
                *font_path = picked.to_string_lossy().into_owned();
            }
        }

        ui.label("Size:");
        ui.add(egui::DragValue::new(size).speed(0.5).range(size_range).suffix(" pt"));
    });
}
