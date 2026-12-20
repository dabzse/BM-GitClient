// BM::GitClient — Application Settings
//
// Ported from src/conf/Settings.h/.cpp
// Uses a JSON file for persistence instead of QSettings.
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::fonts::FontSettings;
use super::portable;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

const APP_DIR_NAME: &str = "bm-git-client";
const SETTINGS_FILE: &str = "settings.json";

/// Prompt configuration — when to show confirmation dialogs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptSettings {
    pub stash: bool,
    pub merge: bool,
    pub revert: bool,
    pub cherry_pick: bool,
    pub stage_directories: bool,
    pub stage_large_files: bool,
}

impl Default for PromptSettings {
    fn default() -> Self {
        Self {
            stash: true,
            merge: true,
            revert: true,
            cherry_pick: true,
            stage_directories: true,
            stage_large_files: true,
        }
    }
}

/// Diff display settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffSettings {
    pub wrap_lines: bool,
    pub ignore_whitespace: bool,
    pub context_lines: u32,
}

impl Default for DiffSettings {
    fn default() -> Self {
        Self {
            wrap_lines: false,
            ignore_whitespace: false,
            context_lines: 3,
        }
    }
}

/// How changed and working-tree file lists are displayed by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FileViewMode {
    #[default]
    Flat,
    Tree,
}

/// Which side of the titlebar shows close/minimize/maximize buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WindowButtonPosition {
    #[default]
    Left,
    Right,
    System,
}

/// Application-wide settings, persisted to disk as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Last opened repository path.
    pub last_path: String,
    /// Diff display settings.
    pub diff: DiffSettings,
    /// Prompt dialog settings.
    pub prompts: PromptSettings,
    /// Custom hotkey overrides (action → key combo).
    pub hotkeys: HashMap<String, String>,
    /// Hide untracked files in status.
    pub hide_untracked: bool,
    /// Window dimensions [width, height].
    pub window_size: [f32; 2],
    /// Window position [x, y] on screen, if known.
    pub window_pos: Option<[f32; 2]>,
    /// Whether the main window was maximized.
    pub window_maximized: bool,
    /// Vertical split ratio between Commit History (top) and Detail/Diff (bottom).
    pub graph_split_ratio: f32,
    /// Persisted width of the left sidebar panel.
    pub sidebar_width: f32,
    /// Persisted width of the right Commit panel.
    pub commit_panel_width: f32,
    /// Persisted width of the left Changed Files list in Commit/Compare detail view.
    pub commit_detail_left_width: f32,
    /// Visibility toggles for layout panels & commit graph tree.
    pub show_sidebar: bool,
    pub show_top_panel: bool,
    pub show_bottom_panel: bool,
    pub show_commit_panel: bool,
    pub show_commit_graph: bool,
    /// Whether dark mode is on.
    pub dark_mode: bool,
    /// Window control button placement (Left / Right / System native chrome).
    pub window_controls: WindowButtonPosition,
    /// Reopen the previously open repository tabs when the application starts.
    pub reopen_last_repos: bool,
    /// Ordered repository paths that were open in tabs during the last session.
    pub last_open_repos: Vec<String>,
    /// Index of the active repository tab from the last session.
    pub last_active_repo: usize,
    /// Name of the active workspace, if any.
    pub active_workspace: Option<String>,
    /// Default layout for Changed Files and Working Tree file lists.
    pub default_file_view: FileViewMode,
    /// Font family and size preferences for UI and code/diff views.
    pub fonts: FontSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_path: dirs::home_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            diff: DiffSettings::default(),
            prompts: PromptSettings::default(),
            hotkeys: HashMap::new(),
            hide_untracked: false,
            window_size: [1280.0, 800.0],
            window_pos: None,
            window_maximized: false,
            graph_split_ratio: 0.48,
            sidebar_width: 245.0,
            commit_panel_width: 275.0,
            commit_detail_left_width: 320.0,
            show_sidebar: true,
            show_top_panel: true,
            show_bottom_panel: true,
            show_commit_panel: true,
            show_commit_graph: true,
            dark_mode: true,
            window_controls: WindowButtonPosition::Left,
            reopen_last_repos: true,
            last_open_repos: Vec::new(),
            last_active_repo: 0,
            active_workspace: None,
            default_file_view: FileViewMode::Flat,
            fonts: FontSettings::default(),
        }
    }
}

impl Settings {
    /// Load settings from disk, or return defaults.
    pub fn load() -> Self {
        Self::load_from(&Self::settings_path())
    }

    /// Load settings from a specific file, decoding any portable path placeholders.
    pub fn load_from(path: &std::path::Path) -> Self {
        let mut settings: Self = match std::fs::read_to_string(path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
            Err(_) => Self::default(),
        };
        settings.decode_paths_in_place();
        settings
    }

    /// Save settings to disk.
    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::settings_path())
    }

    /// Save settings to a specific file with portable `~/` and `${PORTABLE_ROOT}/` paths.
    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let encoded = self.to_portable();
        let json = serde_json::to_string_pretty(&encoded)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    /// Convert absolute paths in this struct into portable representations for JSON storage.
    pub fn to_portable(&self) -> Self {
        let mut out = self.clone();
        out.last_path = portable::encode_path(&self.last_path);
        out.last_open_repos = self
            .last_open_repos
            .iter()
            .map(|p| portable::encode_path(p))
            .collect();
        out.fonts.ui_font_path = portable::encode_path(&self.fonts.ui_font_path);
        out.fonts.mono_font_path = portable::encode_path(&self.fonts.mono_font_path);
        out
    }

    /// Expand portable placeholders back into native local paths after loading JSON.
    pub fn decode_paths_in_place(&mut self) {
        if !self.last_path.trim().is_empty() {
            self.last_path = portable::decode_path(&self.last_path);
        }
        for p in &mut self.last_open_repos {
            *p = portable::decode_path(p);
        }
        if !self.fonts.ui_font_path.trim().is_empty() {
            self.fonts.ui_font_path = portable::decode_path(&self.fonts.ui_font_path);
        }
        if !self.fonts.mono_font_path.trim().is_empty() {
            self.fonts.mono_font_path = portable::decode_path(&self.fonts.mono_font_path);
        }
    }

    /// Get a hotkey binding for an action, if set.
    pub fn hotkey(&self, action: &str) -> Option<&str> {
        self.hotkeys.get(action).map(|s| s.as_str())
    }

    /// Set a hotkey binding.
    pub fn set_hotkey(&mut self, action: &str, hotkey: &str) {
        self.hotkeys.insert(action.to_string(), hotkey.to_string());
    }

    // Directory helpers

    /// The user-specific application data directory.
    /// Linux: ~/.local/share/bm-git-client/
    /// macOS: ~/Library/Application Support/bm-git-client/
    /// Windows: C:\Users\<user>\AppData\Local\bm-git-client\
    pub fn app_data_dir() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(APP_DIR_NAME)
    }

    /// Active configuration directory (OS user config dir or portable data folder beside exe).
    pub fn config_dir() -> PathBuf {
        portable::config_dir()
    }

    /// Full path to the settings JSON file.
    pub fn settings_path() -> PathBuf {
        Self::config_dir().join(SETTINGS_FILE)
    }

    /// Themes directory.
    pub fn themes_dir() -> PathBuf {
        Self::app_data_dir().join("themes")
    }

    /// Plugins directory.
    pub fn plugins_dir() -> PathBuf {
        Self::app_data_dir().join("plugins")
    }

    /// Temporary directory for the app.
    pub fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(APP_DIR_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_json_round_trip_preserves_prompts_and_diff_prefs() {
        let mut s = Settings::default();
        s.dark_mode = false;
        s.diff.context_lines = 7;
        s.diff.ignore_whitespace = true;
        s.prompts.stash = true;
        s.prompts.stage_large_files = true;
        s.window_controls = WindowButtonPosition::Right;
        s.reopen_last_repos = false;
        s.last_open_repos = vec!["/tmp/a".to_string(), "/tmp/b".to_string()];
        s.last_active_repo = 1;
        s.active_workspace = Some("Core".to_string());
        s.default_file_view = FileViewMode::Tree;
        s.fonts.ui_size = 15.0;
        s.fonts.mono_size = 13.5;
        s.fonts.mono_family = "Hack Regular".to_string();
        s.window_size = [1440.0, 920.0];
        s.window_pos = Some([80.0, 45.0]);
        s.sidebar_width = 290.0;
        s.commit_panel_width = 310.0;
        s.commit_detail_left_width = 340.0;
        s.graph_split_ratio = 0.55;
        s.show_commit_graph = false;

        let json = serde_json::to_string(&s).unwrap();
        let parsed: Settings = serde_json::from_str(&json).unwrap();
        assert!(!parsed.dark_mode);
        assert_eq!(parsed.diff.context_lines, 7);
        assert!(parsed.diff.ignore_whitespace);
        assert!(parsed.prompts.stash);
        assert!(parsed.prompts.stage_large_files);
        assert_eq!(parsed.window_controls, WindowButtonPosition::Right);
        assert!(!parsed.reopen_last_repos);
        assert_eq!(parsed.last_open_repos, vec!["/tmp/a", "/tmp/b"]);
        assert_eq!(parsed.last_active_repo, 1);
        assert_eq!(parsed.active_workspace.as_deref(), Some("Core"));
        assert_eq!(parsed.default_file_view, FileViewMode::Tree);
        assert_eq!(parsed.fonts.ui_size, 15.0);
        assert_eq!(parsed.fonts.mono_size, 13.5);
        assert_eq!(parsed.fonts.mono_family, "Hack Regular");
        assert_eq!(parsed.window_size, [1440.0, 920.0]);
        assert_eq!(parsed.window_pos, Some([80.0, 45.0]));
        assert!((parsed.sidebar_width - 290.0).abs() < 0.01);
        assert!((parsed.commit_panel_width - 310.0).abs() < 0.01);
        assert!((parsed.commit_detail_left_width - 340.0).abs() < 0.01);
        assert!((parsed.graph_split_ratio - 0.55).abs() < 0.01);
        assert!(!parsed.show_commit_graph);

        // Older config files without session/workspace fields default reopen_last_repos to true.
        let legacy: Settings = serde_json::from_str(r#"{"dark_mode": false}"#).unwrap();
        assert!(!legacy.dark_mode);
        assert!(legacy.reopen_last_repos);
        assert!(legacy.last_open_repos.is_empty());
        assert_eq!(legacy.active_workspace, None);
        assert_eq!(legacy.default_file_view, FileViewMode::Flat);
    }

    #[test]
    fn portable_settings_export_and_import_encode_home_paths() {
        if let Some(home) = dirs::home_dir() {
            let tmp = std::env::temp_dir().join(format!(
                "bm_git_client_settings_port_test_{}.json",
                std::process::id()
            ));
            let repo_in_home = home.join("projects/demo");

            let mut s = Settings::default();
            s.last_path = repo_in_home.to_string_lossy().into_owned();
            s.last_open_repos = vec![repo_in_home.to_string_lossy().into_owned()];
            s.save_to(&tmp).unwrap();

            let raw = std::fs::read_to_string(&tmp).unwrap();
            assert!(raw.contains("~/projects/demo"));

            let loaded = Settings::load_from(&tmp);
            assert!(loaded.last_path.replace('\\', "/").ends_with("projects/demo"));
            assert_eq!(loaded.last_open_repos.len(), 1);
            let _ = std::fs::remove_file(&tmp);
        }
    }
}
