// BM::GitClient — Plugin system
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::Path;

#[derive(Debug, Clone)]
pub struct PluginInfo {
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Debug, Default)]
pub struct PluginManager { plugins: Vec<PluginInfo> }

impl PluginManager {
    pub fn scan(dir: &Path) -> Self {
        let mut plugins = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let meta = path.join("plugin.toml");
                    if meta.exists() {
                        if let Ok(content) = std::fs::read_to_string(&meta) {
                            if let Ok(m) = toml::from_str::<PluginMeta>(&content) {
                                plugins.push(PluginInfo {
                                    name: m.name, version: m.version,
                                    description: m.description.unwrap_or_default(),
                                    enabled: m.enabled.unwrap_or(true),
                                });
                            }
                        }
                    }
                }
            }
        }
        Self { plugins }
    }
    pub fn plugins(&self) -> &[PluginInfo] { &self.plugins }
}

#[derive(serde::Deserialize)]
struct PluginMeta {
    name: String, version: String,
    description: Option<String>, enabled: Option<bool>,
}
