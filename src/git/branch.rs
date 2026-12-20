// BM::GitClient — Branch wrapper
//
// Wraps git2::Branch, ported from src/git/Branch.h/.cpp
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::{GitError, Result};
use git2::{BranchType, Oid};

/// Represents a git branch (local or remote tracking).
#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    pub refname: String,
    pub target: Oid,
    pub branch_type: BranchType,
    pub upstream: Option<String>,
    pub is_head: bool,
}

impl Branch {
    pub fn from_git2(branch: &git2::Branch<'_>, branch_type: BranchType) -> Option<Self> {
        let name = branch.name().ok()?.to_string();
        let reference = branch.get();
        let refname = reference.name().ok()?.to_string();
        let target = reference.target().or_else(|| reference.resolve().ok().and_then(|r| r.target()))?;
        let upstream = branch.upstream().ok().and_then(|u| u.name().ok().map(|s| s.to_string()));
        let is_head = branch.is_head();
        Some(Self { name, refname, target, branch_type, upstream, is_head })
    }

    pub fn is_local(&self) -> bool { self.branch_type == BranchType::Local }
    pub fn is_remote(&self) -> bool { self.branch_type == BranchType::Remote }

    pub fn rename(repo: &git2::Repository, old_name: &str, new_name: &str, force: bool) -> Result<()> {
        let mut branch = repo.find_branch(old_name, BranchType::Local)?;
        branch.rename(new_name, force)?;
        Ok(())
    }

    pub fn delete(repo: &git2::Repository, name: &str, branch_type: BranchType) -> Result<()> {
        let mut branch = repo.find_branch(name, branch_type)?;
        branch.delete()?;
        Ok(())
    }

    pub fn is_merged(repo: &git2::Repository, name: &str) -> Result<bool> {
        let branch = repo.find_branch(name, BranchType::Local)?;
        let branch_commit = branch.get().target().ok_or_else(|| GitError::InvalidReference(name.to_string()))?;
        let head = repo.head()?;
        let head_commit = head.target().ok_or_else(|| GitError::InvalidReference("HEAD".to_string()))?;
        Ok(repo.graph_descendant_of(head_commit, branch_commit)?)
    }

    pub fn is_name_valid(name: &str) -> bool {
        git2::Reference::is_valid_name(&format!("refs/heads/{}", name))
    }
}
