// BM::GitClient — Submodule wrapper
// Ported from src/git/Submodule.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;

/// Submodule status flags.
#[derive(Debug, Clone, Copy)]
pub struct SubmoduleStatus {
    pub is_in_head: bool,
    pub is_in_index: bool,
    pub is_in_config: bool,
    pub is_in_workdir: bool,
    pub has_modified: bool,
    pub has_untracked: bool,
}

/// Info about a git submodule.
#[derive(Debug, Clone)]
pub struct SubmoduleInfo {
    pub name: String,
    pub path: String,
    pub url: Option<String>,
    pub head_id: Option<git2::Oid>,
}

/// Submodule operations wrapper.
pub struct Submodule;

impl Submodule {
    /// List all submodules.
    pub fn list(repo: &git2::Repository) -> Result<Vec<SubmoduleInfo>> {
        let mut subs = Vec::new();
        repo.submodules()?.iter().for_each(|sub| {
            subs.push(SubmoduleInfo {
                name: sub.name().unwrap_or("").to_string(),
                path: sub.path().to_string_lossy().to_string(),
                url: sub.url().ok().flatten().map(|s| s.to_string()),
                head_id: sub.head_id().map(|id| id.to_owned()),
            });
        });
        Ok(subs)
    }

    /// Update submodules (init + update).
    pub fn update(repo: &git2::Repository, name: &str, init: bool) -> Result<()> {
        let mut sub = repo.find_submodule(name)?;
        sub.update(init, None)?;
        Ok(())
    }
}
