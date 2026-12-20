// BM::GitClient — Workspace configuration & persistence
//
// Ported/extended configuration module for named repository groups.
// SPDX-License-Identifier: AGPL-3.0-or-later

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use super::portable;
use super::settings::Settings;

/// A named collection of repositories (like GitKraken workspaces).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Workspace {
    /// Human-readable workspace name.
    pub name: String,
    /// Ordered list of repository root paths belonging to this workspace.
    #[serde(default)]
    pub repo_paths: Vec<String>,
}

/// Manages named workspaces persisted to JSON on disk.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WorkspaceStore {
    #[serde(default)]
    workspaces: Vec<Workspace>,
    #[serde(skip)]
    storage_path: PathBuf,
}

impl WorkspaceStore {
    /// Default storage path inside the application config directory.
    pub fn default_path() -> PathBuf {
        Settings::config_dir().join("workspaces.json")
    }

    /// Normalize a repository path into a canonical UTF-8 string when possible.
    pub fn normalize_path(path: &str) -> String {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        std::fs::canonicalize(trimmed)
            .unwrap_or_else(|_| PathBuf::from(trimmed))
            .to_string_lossy()
            .into_owned()
    }

    /// Deduplicate and normalize repository paths while preserving order.
    fn dedup_paths<I, S>(paths: I) -> Vec<String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out: Vec<String> = Vec::new();
        for p in paths {
            let norm = Self::normalize_path(p.as_ref());
            if !norm.is_empty() && !out.iter().any(|existing| existing == &norm) {
                out.push(norm);
            }
        }
        out
    }

    /// Load workspaces from disk (returning an empty store if missing).
    pub fn load() -> Self {
        Self::load_from(Self::default_path())
    }

    /// Load workspaces from a custom file path, expanding portable placeholders.
    pub fn load_from<P: AsRef<Path>>(path: P) -> Self {
        let storage_path = path.as_ref().to_path_buf();
        if storage_path.exists() {
            if let Ok(data) = std::fs::read_to_string(&storage_path) {
                if let Ok(mut store) = serde_json::from_str::<WorkspaceStore>(&data) {
                    store.storage_path = storage_path;
                    for ws in &mut store.workspaces {
                        let decoded: Vec<String> = ws
                            .repo_paths
                            .iter()
                            .map(|p| portable::decode_path(p))
                            .collect();
                        ws.repo_paths = Self::dedup_paths(&decoded);
                    }
                    return store;
                }
            }
        }
        Self {
            workspaces: Vec::new(),
            storage_path,
        }
    }

    /// Create an empty workspace store backed by `path` (useful in tests).
    pub fn new_with_path<P: AsRef<Path>>(path: P) -> Self {
        Self {
            workspaces: Vec::new(),
            storage_path: path.as_ref().to_path_buf(),
        }
    }

    /// Persist workspaces to disk with portable paths.
    pub fn save(&self) -> std::io::Result<()> {
        if self.storage_path.as_os_str().is_empty() {
            return Ok(());
        }
        self.save_to(&self.storage_path)
    }

    /// Export workspaces to an arbitrary JSON file using portable path placeholders.
    pub fn save_to<P: AsRef<Path>>(&self, path: P) -> std::io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let portable_store = Self {
            workspaces: self
                .workspaces
                .iter()
                .map(|w| Workspace {
                    name: w.name.clone(),
                    repo_paths: w
                        .repo_paths
                        .iter()
                        .map(|p| portable::encode_path(p))
                        .collect(),
                })
                .collect(),
            storage_path: PathBuf::new(),
        };
        let wrapper = serde_json::to_string_pretty(&portable_store).map_err(std::io::Error::other)?;
        std::fs::write(path, wrapper)
    }

    /// Import/merge workspaces from another JSON file, returning how many were added/updated.
    pub fn import_from<P: AsRef<Path>>(&mut self, path: P) -> Result<usize, String> {
        let data = std::fs::read_to_string(path.as_ref())
            .map_err(|e| format!("Failed to read {}: {}", path.as_ref().display(), e))?;
        let parsed: Vec<Workspace> = if let Ok(store) = serde_json::from_str::<WorkspaceStore>(&data) {
            store.workspaces
        } else {
            serde_json::from_str::<Vec<Workspace>>(&data)
                .map_err(|e| format!("Invalid workspace JSON: {}", e))?
        };
        let mut count = 0usize;
        for ws in parsed {
            let name = ws.name.trim();
            if name.is_empty() {
                continue;
            }
            let decoded: Vec<String> = ws
                .repo_paths
                .iter()
                .map(|p| portable::decode_path(p))
                .collect();
            let clean_paths = Self::dedup_paths(&decoded);
            if let Some(existing) = self.find_mut(name) {
                for p in clean_paths {
                    if !existing.repo_paths.contains(&p) {
                        existing.repo_paths.push(p);
                    }
                }
            } else {
                self.workspaces.push(Workspace {
                    name: name.to_string(),
                    repo_paths: clean_paths,
                });
            }
            count += 1;
        }
        let _ = self.save();
        Ok(count)
    }

    /// All configured workspaces.
    pub fn workspaces(&self) -> &[Workspace] {
        &self.workspaces
    }

    /// Look up a workspace by name (case-sensitive).
    pub fn find(&self, name: &str) -> Option<&Workspace> {
        let key = name.trim();
        self.workspaces.iter().find(|w| w.name == key)
    }

    /// Mutable lookup by name.
    pub fn find_mut(&mut self, name: &str) -> Option<&mut Workspace> {
        let key = name.trim();
        self.workspaces.iter_mut().find(|w| w.name == key)
    }

    /// Create a new empty workspace or replace/update its repository list if `name` exists.
    pub fn upsert_from_paths<I, S>(&mut self, name: &str, paths: I) -> Result<(), String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let clean = name.trim();
        if clean.is_empty() {
            return Err("Workspace name cannot be empty.".to_string());
        }
        let repo_paths = Self::dedup_paths(paths);
        if let Some(existing) = self.find_mut(clean) {
            existing.repo_paths = repo_paths;
        } else {
            self.workspaces.push(Workspace {
                name: clean.to_string(),
                repo_paths,
            });
        }
        let _ = self.save();
        Ok(())
    }

    /// Create a new empty workspace, rejecting duplicates.
    pub fn create(&mut self, name: &str) -> Result<(), String> {
        let clean = name.trim();
        if clean.is_empty() {
            return Err("Workspace name cannot be empty.".to_string());
        }
        if self.find(clean).is_some() {
            return Err(format!("Workspace '{clean}' already exists."));
        }
        self.workspaces.push(Workspace {
            name: clean.to_string(),
            repo_paths: Vec::new(),
        });
        let _ = self.save();
        Ok(())
    }

    /// Rename an existing workspace.
    pub fn rename(&mut self, old_name: &str, new_name: &str) -> Result<(), String> {
        let old_clean = old_name.trim();
        let new_clean = new_name.trim();
        if new_clean.is_empty() {
            return Err("New workspace name cannot be empty.".to_string());
        }
        if old_clean == new_clean {
            return Ok(());
        }
        if self.find(new_clean).is_some() {
            return Err(format!("Workspace '{new_clean}' already exists."));
        }
        let Some(ws) = self.find_mut(old_clean) else {
            return Err(format!("Workspace '{old_clean}' not found."));
        };
        ws.name = new_clean.to_string();
        let _ = self.save();
        Ok(())
    }

    /// Delete a workspace by name. Returns `true` if removed.
    pub fn delete(&mut self, name: &str) -> bool {
        let key = name.trim();
        let before = self.workspaces.len();
        self.workspaces.retain(|w| w.name != key);
        let removed = self.workspaces.len() != before;
        if removed {
            let _ = self.save();
        }
        removed
    }

    /// Add a repository path to an existing workspace (deduplicated).
    pub fn add_repo(&mut self, workspace_name: &str, repo_path: &str) -> Result<bool, String> {
        let norm = Self::normalize_path(repo_path);
        if norm.is_empty() {
            return Err("Repository path cannot be empty.".to_string());
        }
        let Some(ws) = self.find_mut(workspace_name) else {
            return Err(format!("Workspace '{workspace_name}' not found."));
        };
        if ws.repo_paths.iter().any(|p| p == &norm) {
            return Ok(false);
        }
        ws.repo_paths.push(norm);
        let _ = self.save();
        Ok(true)
    }

    /// Remove a repository path from a workspace.
    pub fn remove_repo(&mut self, workspace_name: &str, repo_path: &str) -> bool {
        let norm = Self::normalize_path(repo_path);
        let canon = portable::decode_path(&portable::encode_path(repo_path));
        let Some(ws) = self.find_mut(workspace_name) else {
            return false;
        };
        let before = ws.repo_paths.len();
        ws.repo_paths
            .retain(|p| p != &norm && p != repo_path && p != &canon);
        let removed = ws.repo_paths.len() != before;
        if removed {
            let _ = self.save();
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTestDir(PathBuf);
    impl TempTestDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_client_ws_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempTestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn workspace_crud_and_persistence() {
        let dir = TempTestDir::new("crud");
        let path = dir.0.join("workspaces.json");

        let mut store = WorkspaceStore::new_with_path(&path);
        assert!(store.workspaces().is_empty());

        store.create("Backend").unwrap();
        assert!(store.create("Backend").is_err());
        assert!(store.create("   ").is_err());

        let repo_a = dir.0.join("repo-a").to_string_lossy().into_owned();
        let ui_1 = dir.0.join("ui-1").to_string_lossy().into_owned();
        let ui_2 = dir.0.join("ui-2").to_string_lossy().into_owned();
        let expected_repo_a = crate::conf::portable::decode_path(&crate::conf::portable::encode_path(&repo_a));
        let expected_ui_1 = crate::conf::portable::decode_path(&crate::conf::portable::encode_path(&ui_1));
        let expected_ui_2 = crate::conf::portable::decode_path(&crate::conf::portable::encode_path(&ui_2));

        let added = store.add_repo("Backend", &repo_a).unwrap();
        assert!(added);
        // Duplicate normalized path is ignored.
        let added_dup = store.add_repo("Backend", &repo_a).unwrap();
        assert!(!added_dup);
        assert_eq!(store.find("Backend").unwrap().repo_paths.len(), 1);

        store
            .upsert_from_paths("Frontend", [ui_1.as_str(), ui_2.as_str(), ui_1.as_str()])
            .unwrap();
        assert_eq!(store.find("Frontend").unwrap().repo_paths.len(), 2);

        store.rename("Backend", "Core Services").unwrap();
        assert!(store.find("Backend").is_none());
        assert_eq!(store.find("Core Services").unwrap().repo_paths.len(), 1);

        // Reload from disk and verify contents survive round-trip.
        let reloaded = WorkspaceStore::load_from(&path);
        assert_eq!(reloaded.workspaces().len(), 2);
        assert_eq!(
            reloaded.find("Core Services").unwrap().repo_paths,
            vec![expected_repo_a]
        );
        assert_eq!(
            reloaded.find("Frontend").unwrap().repo_paths,
            vec![expected_ui_1, expected_ui_2.clone()]
        );

        let mut reloaded = reloaded;
        assert!(reloaded.remove_repo("Frontend", &ui_1));
        assert_eq!(
            reloaded.find("Frontend").unwrap().repo_paths,
            vec![expected_ui_2]
        );
        assert!(reloaded.delete("Core Services"));
        assert_eq!(reloaded.workspaces().len(), 1);
    }

    #[test]
    fn export_and_import_merge_preserves_portable_home_paths() {
        let dir = TempTestDir::new("port_io");
        let export_path = dir.0.join("exported.json");

        let mut src = WorkspaceStore::new_with_path(dir.0.join("src.json"));
        let home_repo = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("portable_test_repo");
        src.upsert_from_paths("Team", [home_repo.to_string_lossy().as_ref()])
            .unwrap();
        src.save_to(&export_path).unwrap();

        if dirs::home_dir().is_some() {
            let raw_json = std::fs::read_to_string(&export_path).unwrap();
            assert!(raw_json.contains("~/portable_test_repo"));
        }

        let mut dst = WorkspaceStore::new_with_path(dir.0.join("dst.json"));
        dst.upsert_from_paths("Team", ["/tmp/existing"]).unwrap();
        let imported = dst.import_from(&export_path).unwrap();
        assert_eq!(imported, 1);
        let merged = &dst.find("Team").unwrap().repo_paths;
        assert_eq!(merged.len(), 2);
        assert!(merged
            .iter()
            .any(|p| p.replace('\\', "/").ends_with("portable_test_repo")));
    }
}
