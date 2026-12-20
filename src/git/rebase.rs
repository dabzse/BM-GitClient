// BM::GitClient — Rebase wrapper
// Ported from src/git/Rebase.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::{GitError, Result};
use git2::Oid;

/// Status of a rebase operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseStatus {
    Init, InitError, Ongoing, CommitInvalid, Conflict,
    PatchSuccess, Error, Finished,
}

/// Rebase operation information.
#[derive(Debug)]
pub struct RebaseOperation {
    pub kind: RebaseOperationType,
    pub id: Oid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseOperationType { Pick, Reword, Edit, Squash, Fixup, Drop, Exec }

/// Planned entry for an interactive commit reorder / squash / drop execution.
#[derive(Debug, Clone)]
pub struct RebasePlanEntry {
    pub commit_id: Oid,
    pub action: RebaseOperationType,
    pub new_message: Option<String>,
}

/// Rebase wrapper providing interactive rebase operations.
pub struct Rebase;

impl Rebase {
    /// Execute a planned interactive rebase (`Pick`/`Reword`/`Squash`/`Fixup`/`Drop`) onto
    /// `onto_oid` in-memory using `cherrypick_commit`, updating HEAD only if all steps succeed.
    pub fn execute_plan(
        repo: &git2::Repository,
        onto_oid: Oid,
        entries: &[RebasePlanEntry],
    ) -> Result<Oid> {
        let statuses = repo.statuses(None)?;
        let dirty = statuses.iter().any(|e| {
            let s = e.status();
            !s.is_ignored() && !s.is_wt_new()
        });
        if dirty {
            return Err(GitError::RebaseError(
                "Working tree has uncommitted changes; stash or commit before rebasing".into(),
            ));
        }

        let sig = repo.signature()?;
        let mut current_tip = repo.find_commit(onto_oid)?;
        let mut has_kept_commit = false;

        for entry in entries {
            let orig = repo.find_commit(entry.commit_id)?;
            match entry.action {
                RebaseOperationType::Drop => continue,
                RebaseOperationType::Edit | RebaseOperationType::Exec => {
                    return Err(GitError::RebaseError(
                        "Edit/Exec rebase actions are not supported in in-memory apply".into(),
                    ));
                }
                RebaseOperationType::Pick | RebaseOperationType::Reword => {
                    let mut idx = repo.cherrypick_commit(&orig, &current_tip, 0, None)?;
                    if idx.has_conflicts() {
                        return Err(GitError::RebaseError(format!(
                            "Conflict while applying commit {}",
                            &orig.id().to_string()[..7]
                        )));
                    }
                    let tree_id = idx.write_tree_to(repo)?;
                    let tree = repo.find_tree(tree_id)?;
                    let msg = entry
                        .new_message
                        .as_deref()
                        .or_else(|| orig.message().ok())
                        .unwrap_or("");
                    let new_oid = repo.commit(
                        None,
                        &orig.author(),
                        &sig,
                        msg,
                        &tree,
                        &[&current_tip],
                    )?;
                    current_tip = repo.find_commit(new_oid)?;
                    has_kept_commit = true;
                }
                RebaseOperationType::Squash | RebaseOperationType::Fixup => {
                    if !has_kept_commit {
                        return Err(GitError::RebaseError(
                            "Cannot squash/fixup the very first commit in the rebase plan".into(),
                        ));
                    }
                    let mut idx = repo.cherrypick_commit(&orig, &current_tip, 0, None)?;
                    if idx.has_conflicts() {
                        return Err(GitError::RebaseError(format!(
                            "Conflict while squashing commit {}",
                            &orig.id().to_string()[..7]
                        )));
                    }
                    let tree_id = idx.write_tree_to(repo)?;
                    let tree = repo.find_tree(tree_id)?;
                    let parent = current_tip.parent(0)?;
                    let combined_msg = if entry.action == RebaseOperationType::Fixup {
                        current_tip.message().unwrap_or("").to_string()
                    } else {
                        let base_msg = current_tip.message().unwrap_or("").trim_end();
                        let extra_msg = entry
                            .new_message
                            .as_deref()
                            .or_else(|| orig.message().ok())
                            .unwrap_or("")
                            .trim();
                        if extra_msg.is_empty() {
                            base_msg.to_string()
                        } else {
                            format!("{}\n\n{}", base_msg, extra_msg)
                        }
                    };
                    let new_oid = repo.commit(
                        None,
                        &current_tip.author(),
                        &sig,
                        &combined_msg,
                        &tree,
                        &[&parent],
                    )?;
                    current_tip = repo.find_commit(new_oid)?;
                }
            }
        }

        // Atomically advance current branch ref (or detached HEAD) and sync working tree
        let head = repo.head()?;
        if head.is_branch() {
            if let Ok(refname) = head.name() {
                repo.reference(
                    refname,
                    current_tip.id(),
                    true,
                    "interactive rebase",
                )?;
                repo.set_head(refname)?;
            }
        } else {
            repo.set_head_detached(current_tip.id())?;
        }
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
        Ok(current_tip.id())
    }
    /// Start an interactive rebase onto a target.
    pub fn start(repo: &git2::Repository, onto: Oid) -> Result<()> {
        let annotated = repo.find_annotated_commit(onto)?;
        let mut opts = git2::RebaseOptions::new();
        repo.rebase(None, Some(&annotated), None, Some(&mut opts))?;
        Ok(())
    }

    /// Continue a rebase that is in progress.
    pub fn continue_rebase(repo: &git2::Repository, message: Option<&str>) -> Result<RebaseStatus> {
        let mut rebase = repo.open_rebase(None)?;
        let sig = repo.signature()?;
        if let Some(msg) = message {
            // Commit the current operation with the given message
            match rebase.commit(None, &sig, Some(msg)) {
                Ok(_) => {},
                Err(e) => return Err(GitError::RebaseError(e.message().to_string())),
            }
        }
        // Try to advance to the next operation
        match rebase.next() {
            Some(Ok(_)) => Ok(RebaseStatus::Ongoing),
            Some(Err(e)) if e.code() == git2::ErrorCode::MergeConflict => Ok(RebaseStatus::Conflict),
            Some(Err(e)) => Err(GitError::RebaseError(e.message().to_string())),
            None => {
                rebase.finish(Some(&sig))?;
                Ok(RebaseStatus::Finished)
            }
        }
    }

    /// Abort an in-progress rebase.
    pub fn abort(repo: &git2::Repository) -> Result<()> {
        let mut rebase = repo.open_rebase(None)?;
        rebase.abort()?;
        Ok(())
    }

    /// Check if a rebase is currently in progress.
    pub fn is_ongoing(repo: &git2::Repository) -> bool {
        matches!(repo.state(), git2::RepositoryState::Rebase
            | git2::RepositoryState::RebaseInteractive
            | git2::RepositoryState::RebaseMerge)
    }

    /// Get the current operation index.
    pub fn current_operation(repo: &git2::Repository) -> Result<Option<usize>> {
        let mut rebase = repo.open_rebase(None)?;
        Ok(rebase.operation_current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_rebase_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn commit_file(repo: &git2::Repository, name: &str, content: &str, msg: &str) -> Oid {
        let workdir = repo.workdir().unwrap();
        std::fs::write(workdir.join(name), content).unwrap();
        let mut idx = repo.index().unwrap();
        idx.add_path(std::path::Path::new(name)).unwrap();
        idx.write().unwrap();
        let tree_id = idx.write_tree().unwrap();
        let tree = repo.find_tree(tree_id).unwrap();
        let sig = repo.signature().unwrap();
        let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
        let parents: Vec<&git2::Commit> = parent.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &parents).unwrap()
    }

    #[test]
    fn execute_plan_reorder_reword_squash_and_drop() {
        let dir = TempDir::new("plan");
        let repo = git2::Repository::init(&dir.0).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Tester").unwrap();
        cfg.set_str("user.email", "tester@example.com").unwrap();

        let base = commit_file(&repo, "base.txt", "base\n", "Base commit");
        let c1 = commit_file(&repo, "one.txt", "1\n", "First");
        let c2 = commit_file(&repo, "two.txt", "2\n", "Second");
        let c3 = commit_file(&repo, "three.txt", "3\n", "Third");

        let plan = vec![
            RebasePlanEntry {
                commit_id: c3,
                action: RebaseOperationType::Reword,
                new_message: Some("Third reworded".to_string()),
            },
            RebasePlanEntry {
                commit_id: c2,
                action: RebaseOperationType::Drop,
                new_message: None,
            },
            RebasePlanEntry {
                commit_id: c1,
                action: RebaseOperationType::Squash,
                new_message: None,
            },
        ];

        let new_tip = Rebase::execute_plan(&repo, base, &plan).unwrap();
        let tip_commit = repo.find_commit(new_tip).unwrap();
        assert_eq!(tip_commit.parent_id(0).unwrap(), base);
        assert!(tip_commit.message().unwrap().contains("Third reworded"));
        assert!(tip_commit.message().unwrap().contains("First"));
        assert!(dir.0.join("three.txt").exists());
        assert!(dir.0.join("one.txt").exists());
        assert!(!dir.0.join("two.txt").exists());
    }
}
