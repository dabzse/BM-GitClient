// BM::GitClient — RevWalk wrapper
// Ported from src/git/RevWalk.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::commit::Commit;
use super::error::Result;
use git2::Oid;

/// Wraps git2 revision walking to iterate commits.
pub struct RevWalk;

impl RevWalk {
    /// Walk all commits reachable from all refs, sorted by time.
    pub fn all(repo: &git2::Repository) -> Result<Vec<Commit>> {
        let mut walker = repo.revwalk()?;
        walker.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
        walker.push_glob("refs/*")?;
        let commits: Vec<Commit> = walker
            .filter_map(|oid| oid.ok())
            .filter_map(|oid| repo.find_commit(oid).ok())
            .map(|c| Commit::from_git2(&c))
            .collect();
        Ok(commits)
    }

    /// Walk commits from a specific starting point.
    pub fn from_commit(repo: &git2::Repository, start: Oid) -> Result<Vec<Commit>> {
        let mut walker = repo.revwalk()?;
        walker.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
        walker.push(start)?;
        let commits: Vec<Commit> = walker
            .filter_map(|oid| oid.ok())
            .filter_map(|oid| repo.find_commit(oid).ok())
            .map(|c| Commit::from_git2(&c))
            .collect();
        Ok(commits)
    }

    /// Walk commits from HEAD only.
    pub fn from_head(repo: &git2::Repository) -> Result<Vec<Commit>> {
        let mut walker = repo.revwalk()?;
        walker.set_sorting(git2::Sort::TIME | git2::Sort::TOPOLOGICAL)?;
        walker.push_head()?;
        let commits: Vec<Commit> = walker
            .filter_map(|oid| oid.ok())
            .filter_map(|oid| repo.find_commit(oid).ok())
            .map(|c| Commit::from_git2(&c))
            .collect();
        Ok(commits)
    }
}
