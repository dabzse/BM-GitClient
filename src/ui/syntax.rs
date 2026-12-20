// BM::GitClient — Syntax highlighting engine
//
// Uses syntect for file-type-aware syntax highlighting.
// Provides colored text spans and cached egui LayoutJobs for rendering diffs.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::patch::{Hunk, Patch};
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color as SynColor, FontStyle, Theme, ThemeSet};
use syntect::parsing::{SyntaxReference, SyntaxSet};

/// A single styled text span for rendering.
#[derive(Debug, Clone)]
pub struct StyledSpan {
    pub text: String,
    pub fg: egui::Color32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// Syntax highlighting engine backed by syntect.
pub struct SyntaxHighlighter {
    syntax_set: SyntaxSet,
    dark_theme: Theme,
    light_theme: Theme,
}

impl SyntaxHighlighter {
    /// Create a new highlighter with built-in dark and light themes.
    pub fn new() -> Self {
        let syntax_set = SyntaxSet::load_defaults_newlines();
        let theme_set = ThemeSet::load_defaults();
        let dark_theme = theme_set
            .themes
            .get("base16-ocean.dark")
            .or_else(|| theme_set.themes.get("Solarized (dark)"))
            .cloned()
            .unwrap_or_else(|| theme_set.themes.values().next().cloned().unwrap());
        let light_theme = theme_set
            .themes
            .get("InspiredGitHub")
            .or_else(|| theme_set.themes.get("base16-ocean.light"))
            .or_else(|| theme_set.themes.get("Solarized (light)"))
            .cloned()
            .unwrap_or_else(|| dark_theme.clone());
        Self {
            syntax_set,
            dark_theme,
            light_theme,
        }
    }

    fn theme(&self, dark_mode: bool) -> &Theme {
        if dark_mode {
            &self.dark_theme
        } else {
            &self.light_theme
        }
    }

    fn to_egui_color(c: SynColor) -> egui::Color32 {
        egui::Color32::from_rgb(c.r, c.g, c.b)
    }

    /// Find the best syntax definition for a file path (handles filenames and extensions).
    fn find_syntax(&self, path: &str) -> &SyntaxReference {
        if let Ok(Some(syntax)) = self.syntax_set.find_syntax_for_file(path) {
            return syntax;
        }
        let ext = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        self.syntax_set
            .find_syntax_by_extension(ext)
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text())
    }

    /// Highlight all lines of a hunk sequentially (preserving multiline comment/string state).
    pub fn highlight_hunk(&self, hunk: &Hunk, path: &str, dark_mode: bool) -> Vec<Vec<StyledSpan>> {
        let syntax = self.find_syntax(path);
        let theme = self.theme(dark_mode);
        let mut highlighter = HighlightLines::new(syntax, theme);
        let fallback_fg = if dark_mode {
            egui::Color32::from_rgb(205, 210, 225)
        } else {
            egui::Color32::from_rgb(35, 40, 50)
        };

        hunk.lines
            .iter()
            .map(|line| {
                let text = line.content.trim_end_matches(['\n', '\r']);
                let with_nl = format!("{}\n", text);
                match highlighter.highlight_line(&with_nl, &self.syntax_set) {
                    Ok(ranges) => ranges
                        .into_iter()
                        .filter_map(|(style, fragment)| {
                            let clean = fragment.trim_end_matches('\n');
                            if clean.is_empty() {
                                return None;
                            }
                            Some(StyledSpan {
                                text: clean.to_string(),
                                fg: Self::to_egui_color(style.foreground),
                                bold: style.font_style.contains(FontStyle::BOLD),
                                italic: style.font_style.contains(FontStyle::ITALIC),
                                underline: style.font_style.contains(FontStyle::UNDERLINE),
                            })
                        })
                        .collect(),
                    Err(_) => vec![StyledSpan {
                        text: text.to_string(),
                        fg: fallback_fg,
                        bold: false,
                        italic: false,
                        underline: false,
                    }],
                }
            })
            .collect()
    }

    /// Highlight every hunk in a `Patch`.
    pub fn highlight_patch(&self, patch: &Patch, dark_mode: bool) -> Vec<Vec<Vec<StyledSpan>>> {
        if patch.is_binary {
            return Vec::new();
        }
        patch
            .hunks
            .iter()
            .map(|hunk| self.highlight_hunk(hunk, &patch.path, dark_mode))
            .collect()
    }
}

impl Default for SyntaxHighlighter {
    fn default() -> Self {
        Self::new()
    }
}
