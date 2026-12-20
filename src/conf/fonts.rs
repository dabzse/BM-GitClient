// BM::GitClient — Font discovery & egui typography configuration
//
// Lets users pick UI and Monospace font families & sizes safely offline.
// SPDX-License-Identifier: AGPL-3.0-or-later

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Persisted UI and code/diff typography preferences.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FontSettings {
    /// Display name of selected UI font (`"Built-in Default"` or discovered family).
    pub ui_family: String,
    /// Optional explicit font file path for UI text.
    pub ui_font_path: String,
    /// Base UI font size (points).
    pub ui_size: f32,

    /// Display name of selected Monospace font (`"Built-in Default"` or discovered family).
    pub mono_family: String,
    /// Optional explicit font file path for code/diff/commit SHA text.
    pub mono_font_path: String,
    /// Code/diff monospace font size (points).
    pub mono_size: f32,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            ui_family: BUILTIN_FONT_LABEL.to_string(),
            ui_font_path: String::new(),
            ui_size: 13.5,
            mono_family: BUILTIN_FONT_LABEL.to_string(),
            mono_font_path: String::new(),
            mono_size: 12.0,
        }
    }
}

pub const BUILTIN_FONT_LABEL: &str = "Built-in Default";

/// A font candidate discovered in standard OS font directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemFontEntry {
    pub label: String,
    pub path: String,
    pub is_monospace: bool,
}

/// Scan standard OS & user font directories for `.ttf`/`.otf` fonts.
pub fn discover_system_fonts() -> Vec<SystemFontEntry> {
    let mut dirs_to_scan: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        dirs_to_scan.push(PathBuf::from("/System/Library/Fonts"));
        dirs_to_scan.push(PathBuf::from("/Library/Fonts"));
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(home.join("Library/Fonts"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(windir) = std::env::var_os("WINDIR") {
            dirs_to_scan.push(PathBuf::from(windir).join("Fonts"));
        } else {
            dirs_to_scan.push(PathBuf::from(r"C:\Windows\Fonts"));
        }
        if let Some(local) = dirs::data_local_dir() {
            dirs_to_scan.push(local.join("Microsoft/Windows/Fonts"));
        }
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        dirs_to_scan.push(PathBuf::from("/usr/share/fonts"));
        dirs_to_scan.push(PathBuf::from("/usr/local/share/fonts"));
        if let Some(home) = dirs::home_dir() {
            dirs_to_scan.push(home.join(".local/share/fonts"));
            dirs_to_scan.push(home.join(".fonts"));
        }
    }

    let mut found: BTreeMap<String, SystemFontEntry> = BTreeMap::new();
    for root in dirs_to_scan {
        if root.exists() {
            scan_font_dir(&root, 0, &mut found);
        }
    }
    found.into_values().collect()
}

fn scan_font_dir(dir: &Path, depth: usize, out: &mut BTreeMap<String, SystemFontEntry>) {
    if depth > 4 || out.len() >= 180 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_font_dir(&path, depth + 1, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if !matches!(ext.as_deref(), Some("ttf" | "otf")) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let label = stem.replace('_', " ").replace('-', " ");
        let lower = label.to_ascii_lowercase();
        // Skip heavy oblique/italic/bold variants when regular exists unless needed.
        let is_variant = lower.contains("italic")
            || lower.contains("oblique")
            || lower.ends_with(" bold")
            || lower.contains("semibold")
            || lower.contains("extrabold");
        let is_mono = lower.contains("mono")
            || lower.contains("code")
            || lower.contains("hack")
            || lower.contains("consolas")
            || lower.contains("courier")
            || lower.contains("terminus");

        let full_path = path.to_string_lossy().into_owned();
        if !is_variant {
            out.insert(
                label.clone(),
                SystemFontEntry {
                    label,
                    path: full_path,
                    is_monospace: is_mono,
                },
            );
        } else {
            out.entry(label.clone()).or_insert(SystemFontEntry {
                label,
                path: full_path,
                is_monospace: is_mono,
            });
        }
    }
}

fn load_font_into_family(
    fonts: &mut egui::FontDefinitions,
    key: &str,
    family_name: &str,
    font_path: &str,
    target_family: egui::FontFamily,
) {
    let decoded = super::portable::decode_path(font_path);
    let direct = (!decoded.trim().is_empty())
        .then(|| std::fs::read(&decoded).ok())
        .flatten();

    let bytes = direct.or_else(|| {
        let wanted = family_name.trim();
        if wanted.is_empty() || wanted == BUILTIN_FONT_LABEL {
            return None;
        }
        let discovered = discover_system_fonts();
        let entry = discovered
            .iter()
            .find(|e| e.label.eq_ignore_ascii_case(wanted))?;
        std::fs::read(&entry.path).ok()
    });

    if let Some(bytes) = bytes {
        fonts
            .font_data
            .insert(key.to_string(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(target_family)
            .or_default()
            .insert(0, key.to_string());
    }
}

/// Apply custom font families and scaled text sizes to an [`egui::Context`].
pub fn apply_typography(ctx: &egui::Context, cfg: &FontSettings) {
    let mut fonts = egui::FontDefinitions::default();

    load_font_into_family(
        &mut fonts,
        "user_ui_font",
        &cfg.ui_family,
        &cfg.ui_font_path,
        egui::FontFamily::Proportional,
    );
    load_font_into_family(
        &mut fonts,
        "user_mono_font",
        &cfg.mono_family,
        &cfg.mono_font_path,
        egui::FontFamily::Monospace,
    );

    ctx.set_fonts(fonts);

    let ui_sz = cfg.ui_size.clamp(10.0, 24.0);
    let mono_sz = cfg.mono_size.clamp(9.0, 24.0);

    ctx.all_styles_mut(|style| {
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(ui_sz, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(ui_sz, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::new((ui_sz - 2.0).max(9.0), egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new((ui_sz + 4.5).min(30.0), egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::new(mono_sz, egui::FontFamily::Monospace),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_settings_defaults_are_sane() {
        let f = FontSettings::default();
        assert_eq!(f.ui_family, BUILTIN_FONT_LABEL);
        assert_eq!(f.mono_family, BUILTIN_FONT_LABEL);
        assert!(f.ui_size >= 11.0 && f.ui_size <= 18.0);
        assert!(f.mono_size >= 10.0 && f.mono_size <= 18.0);
    }
}
