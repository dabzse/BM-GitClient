// BM::GitClient — Index wrapper
// Ported from src/git/Index.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::{GitError, Result};
use super::patch::{Hunk, Patch};

/// Staged state of a file in the index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StagedState { Unstaged, PartiallyStaged, Staged, Conflicted }

/// Conflict entry info.
#[derive(Debug, Clone)]
pub struct ConflictEntry {
    pub ancestor: Option<git2::Oid>,
    pub ours: Option<git2::Oid>,
    pub theirs: Option<git2::Oid>,
}

/// Index operations wrapper.
pub struct Index;

impl Index {
    /// Stage a list of files (handles added, modified, and deleted working-tree files).
    pub fn stage_files(repo: &git2::Repository, paths: &[&str]) -> Result<()> {
        let workdir = repo.workdir().ok_or_else(|| GitError::Other("Bare repository".into()))?;
        let mut index = repo.index()?;
        for path in paths {
            let rel = std::path::Path::new(path);
            let abs = workdir.join(rel);
            if abs.exists() || abs.symlink_metadata().is_ok() {
                index.add_path(rel)?;
            } else {
                index.remove_path(rel)?;
            }
        }
        index.write()?;
        Ok(())
    }

    /// Unstage a list of files (reset index entry to HEAD, or remove if unborn / newly added).
    pub fn unstage_files(repo: &git2::Repository, paths: &[&str]) -> Result<()> {
        let head_tree = repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .and_then(|c| c.tree().ok());
        let mut index = repo.index()?;

        for path in paths {
            let rel = std::path::Path::new(path);
            if let Some(ref tree) = head_tree {
                if let Ok(entry) = tree.get_path(rel) {
                    let ie = git2::IndexEntry {
                        ctime: git2::IndexTime::new(0, 0),
                        mtime: git2::IndexTime::new(0, 0),
                        dev: 0,
                        ino: 0,
                        mode: entry.filemode() as u32,
                        uid: 0,
                        gid: 0,
                        file_size: 0,
                        id: entry.id(),
                        flags: 0,
                        flags_extended: 0,
                        path: path.as_bytes().to_vec(),
                    };
                    index.add(&ie)?;
                    continue;
                }
            }
            let _ = index.remove_path(rel);
        }
        index.write()?;
        Ok(())
    }

    /// Discard working-tree changes for the given paths (restores tracked files from index,
    /// or removes untracked files when `remove_untracked` is true).
    pub fn discard_workdir_files(
        repo: &git2::Repository,
        paths: &[&str],
        remove_untracked: bool,
    ) -> Result<()> {
        let workdir = repo.workdir().ok_or_else(|| GitError::Other("Bare repository".into()))?;
        let index = repo.index()?;
        let mut tracked_paths = Vec::new();

        for &path in paths {
            let rel = std::path::Path::new(path);
            if index.get_path(rel, 0).is_some() {
                tracked_paths.push(path);
            } else if remove_untracked {
                let abs = workdir.join(rel);
                if abs.is_dir() {
                    std::fs::remove_dir_all(&abs)?;
                } else if abs.exists() || abs.symlink_metadata().is_ok() {
                    std::fs::remove_file(&abs)?;
                }
            }
        }

        if !tracked_paths.is_empty() {
            let mut opts = git2::build::CheckoutBuilder::new();
            opts.force();
            for p in tracked_paths {
                let _ = opts.path(p);
            }
            repo.checkout_index(None, Some(&mut opts))?;
        }
        Ok(())
    }

    /// Apply a single hunk either forward or reversed to the index or working tree.
    pub fn apply_hunk(
        repo: &git2::Repository,
        path: &str,
        hunk: &Hunk,
        reverse: bool,
        location: git2::ApplyLocation,
    ) -> Result<()> {
        let patch_text = Patch::hunk_to_unified_diff(path, hunk, reverse);
        let diff = git2::Diff::from_buffer(patch_text.as_bytes())?;
        repo.apply(&diff, location, None)?;
        Ok(())
    }

    /// Apply only `selected_indices` within `hunk` to the index or working tree.
    pub fn apply_selected_lines(
        repo: &git2::Repository,
        path: &str,
        hunk: &Hunk,
        selected_indices: &std::collections::BTreeSet<usize>,
        reverse: bool,
        location: git2::ApplyLocation,
    ) -> Result<()> {
        let Some(patch_text) =
            Patch::partial_lines_to_unified_diff(path, hunk, selected_indices, reverse)
        else {
            return Err(super::error::GitError::Other(
                "No changed lines selected in hunk".into(),
            ));
        };
        let diff = git2::Diff::from_buffer(patch_text.as_bytes())?;
        repo.apply(&diff, location, None)?;
        Ok(())
    }

    /// Check if a file is tracked in the index.
    pub fn is_tracked(repo: &git2::Repository, path: &str) -> Result<bool> {
        let index = repo.index()?;
        Ok(index.get_path(std::path::Path::new(path), 0).is_some())
    }

    /// Check if the index has conflicts.
    pub fn has_conflicts(repo: &git2::Repository) -> Result<bool> {
        let index = repo.index()?;
        Ok(index.has_conflicts())
    }

    /// Get conflict entries for a path.
    pub fn conflict(repo: &git2::Repository, path: &str) -> Result<Option<ConflictEntry>> {
        let index = repo.index()?;
        if !index.has_conflicts() {
            return Ok(None);
        }
        let conflicts = index.conflicts()?;
        for conflict in conflicts {
            if let Ok(conflict) = conflict {
                let matches = conflict.our.as_ref().map_or(false, |e| {
                    String::from_utf8_lossy(&e.path) == path
                }) || conflict.their.as_ref().map_or(false, |e| {
                    String::from_utf8_lossy(&e.path) == path
                });
                if matches {
                    return Ok(Some(ConflictEntry {
                        ancestor: conflict.ancestor.map(|e| e.id),
                        ours: conflict.our.map(|e| e.id),
                        theirs: conflict.their.map(|e| e.id),
                    }));
                }
            }
        }
        Ok(None)
    }
}
