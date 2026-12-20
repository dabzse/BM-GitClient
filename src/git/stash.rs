// BM::GitClient — Stash wrapper
// Ported from Repository.cpp stash methods
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;
use git2::Oid;

/// A stash entry.
#[derive(Debug, Clone)]
pub struct StashEntry {
    pub index: usize,
    pub message: String,
    pub id: Oid,
}

/// Stash operations wrapper.
pub struct Stash;

impl Stash {
    /// List all stash entries.
    pub fn list(repo: &mut git2::Repository) -> Result<Vec<StashEntry>> {
        let mut entries = Vec::new();
        repo.stash_foreach(|index, message, id| {
            entries.push(StashEntry {
                index,
                message: message.to_string(),
                id: *id,
            });
            true
        })?;
        Ok(entries)
    }

    /// Create a new stash with optional message and untracked-files flag.
    pub fn save_with_flags(
        repo: &mut git2::Repository,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<Oid> {
        let sig = repo.signature()?;
        let msg = message
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("WIP");
        let flags = if include_untracked {
            Some(git2::StashFlags::INCLUDE_UNTRACKED)
        } else {
            None
        };
        let oid = repo.stash_save(&sig, msg, flags)?;
        Ok(oid)
    }

    /// Create a new stash.
    pub fn save(repo: &mut git2::Repository, message: Option<&str>) -> Result<Oid> {
        Self::save_with_flags(repo, message, false)
    }

    /// Apply a stash entry.
    pub fn apply(repo: &mut git2::Repository, index: usize) -> Result<()> {
        repo.stash_apply(index, None)?;
        Ok(())
    }

    /// Drop a stash entry.
    pub fn drop(repo: &mut git2::Repository, index: usize) -> Result<()> {
        repo.stash_drop(index)?;
        Ok(())
    }

    /// Pop (apply + drop) a stash entry.
    pub fn pop(repo: &mut git2::Repository, index: usize) -> Result<()> {
        repo.stash_pop(index, None)?;
        Ok(())
    }
}
