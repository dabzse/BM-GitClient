// BM::GitClient — Recent Repositories
//
// Ported from src/conf/RecentRepositories.h/.cpp
// Persisted as a JSON array of paths.
// SPDX-License-Identifier: AGPL-3.0-or-later

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::portable;
use super::settings::Settings;

const RECENT_FILE: &str = "recent.json";
const MAX_RECENT: usize = 20;

/// A recently opened repository entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentRepository {
    /// Path to the git repository (can be .git dir or workdir).
    pub path: String,
    /// Display name (basename, or extended path if duplicates exist).
    #[serde(skip)]
    pub display_name: String,
}

impl RecentRepository {
    pub fn new(path: &str) -> Self {
        let display = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| path.to_string());
        Self {
            path: path.to_string(),
            display_name: display,
        }
    }
}

/// Manager for recently opened repositories.
#[derive(Debug, Default)]
pub struct RecentRepositories {
    repos: Vec<RecentRepository>,
    storage_override: Option<PathBuf>,
}

impl RecentRepositories {
    /// Load from disk.
    pub fn load() -> Self {
        let path = Self::default_storage_path();
        let mut repos: Vec<RecentRepository> = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        for r in &mut repos {
            r.path = portable::decode_path(&r.path);
        }

        let mut instance = Self {
            repos,
            storage_override: None,
        };
        instance.deduplicate_display_names();
        instance.filter_nonexistent();
        instance
    }

    /// Create an empty manager backed by a custom path (useful in tests).
    #[cfg(test)]
    pub fn new_with_path<P: AsRef<Path>>(path: P) -> Self {
        Self {
            repos: Vec::new(),
            storage_override: Some(path.as_ref().to_path_buf()),
        }
    }

    /// Save to disk.
    pub fn save(&self) -> std::io::Result<()> {
        let path = self
            .storage_override
            .clone()
            .unwrap_or_else(Self::default_storage_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let encoded: Vec<RecentRepository> = self
            .repos
            .iter()
            .map(|r| RecentRepository {
                path: portable::encode_path(&r.path),
                display_name: String::new(),
            })
            .collect();
        let json = serde_json::to_string_pretty(&encoded)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    /// Add a repository path to the front of the list (most recent first).
    /// Removes duplicates and enforces the max limit.
    pub fn add(&mut self, path: &str) {
        // Canonicalize path for dedup
        let canonical = std::fs::canonicalize(path)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| path.to_string());

        // Remove existing entry with same path
        self.repos.retain(|r| {
            let existing = std::fs::canonicalize(&r.path)
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| r.path.clone());
            existing != canonical
        });

        // Prepend
        self.repos.insert(0, RecentRepository::new(&canonical));

        // Enforce max
        if self.repos.len() > MAX_RECENT {
            self.repos.truncate(MAX_RECENT);
        }

        self.deduplicate_display_names();
        let _ = self.save();
    }

    /// Remove entry at index.
    pub fn remove(&mut self, index: usize) {
        if index < self.repos.len() {
            self.repos.remove(index);
            let _ = self.save();
        }
    }

    /// Clear all entries.
    pub fn clear(&mut self) {
        self.repos.clear();
        let _ = self.save();
    }

    /// Get all entries.
    pub fn entries(&self) -> &[RecentRepository] {
        &self.repos
    }

    /// Number of entries.
    pub fn count(&self) -> usize {
        self.repos.len()
    }

    // Private helpers

    fn default_storage_path() -> PathBuf {
        Settings::config_dir().join(RECENT_FILE)
    }

    /// Filter out paths that no longer exist on disk.
    fn filter_nonexistent(&mut self) {
        self.repos.retain(|r| {
            let p = Path::new(&r.path);
            p.exists() || p.join(".git").exists()
        });
    }

    /// If two repos have the same basename, extend their display names
    /// to include parent directory segments until unique.
    fn deduplicate_display_names(&mut self) {
        // First pass: set basenames
        for repo in &mut self.repos {
            repo.display_name = Path::new(&repo.path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| repo.path.clone());
        }

        // Check for duplicates and extend
        let len = self.repos.len();
        for i in 0..len {
            let mut has_dup = false;
            for j in 0..len {
                if i != j && self.repos[i].display_name == self.repos[j].display_name {
                    has_dup = true;
                    break;
                }
            }
            if has_dup {
                // Use more path segments
                let p = Path::new(&self.repos[i].path);
                let components: Vec<_> = p.components().collect();
                if components.len() >= 2 {
                    let last_two: String = components
                        .iter()
                        .rev()
                        .take(2)
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join("/");
                    self.repos[i].display_name = last_two;
                } else {
                    self.repos[i].display_name = self.repos[i].path.clone();
                }
            }
        }
    }
}
