// BM::GitClient — Commit wrapper
//
// Wraps git2::Commit, ported from src/git/Commit.h/.cpp
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::diff::Diff;
use super::error::Result;
use super::signature::Signature;
use git2::Oid;

/// Represents a git commit with convenience methods.
#[derive(Clone)]
pub struct Commit {
    id: Oid,
    summary: String,
    message: String,
    author: Signature,
    committer: Signature,
    parent_ids: Vec<Oid>,
    tree_id: Oid,
}

impl Commit {
    /// Create from a git2 commit object.
    pub fn from_git2(commit: &git2::Commit<'_>) -> Self {
        Self {
            id: commit.id(),
            summary: commit
                .summary()
                .ok()
                .flatten()
                .unwrap_or("(no summary)")
                .to_string(),
            message: commit
                .message()
                .unwrap_or("")
                .to_string(),
            author: Signature::from_git2(&commit.author()),
            committer: Signature::from_git2(&commit.committer()),
            parent_ids: (0..commit.parent_count())
                .filter_map(|i| commit.parent_id(i).ok())
                .collect(),
            tree_id: commit.tree_id(),
        }
    }

    /// The commit OID.
    pub fn id(&self) -> Oid {
        self.id
    }

    /// Short hex representation of the commit ID.
    pub fn short_id(&self) -> String {
        let hex = self.id.to_string();
        hex[..7.min(hex.len())].to_string()
    }

    /// The commit summary (first line of message).
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// The full commit message.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The commit body (message without summary).
    pub fn body(&self) -> &str {
        let msg = &self.message;
        // Skip the summary line and any following blank lines
        if let Some(pos) = msg.find('\n') {
            let rest = &msg[pos + 1..];
            rest.trim_start_matches('\n')
        } else {
            ""
        }
    }

    /// The commit description (summary + optional body preview).
    pub fn description(&self) -> String {
        let body = self.body();
        if body.is_empty() {
            self.summary.clone()
        } else {
            format!("{}\n\n{}", self.summary, body)
        }
    }

    /// The author of the commit.
    pub fn author(&self) -> &Signature {
        &self.author
    }

    /// The committer of the commit.
    pub fn committer(&self) -> &Signature {
        &self.committer
    }

    /// Parent commit OIDs.
    pub fn parent_ids(&self) -> &[Oid] {
        &self.parent_ids
    }

    /// Number of parents.
    pub fn parent_count(&self) -> usize {
        self.parent_ids.len()
    }

    /// Whether this is a merge commit (has more than one parent).
    pub fn is_merge(&self) -> bool {
        self.parent_ids.len() > 1
    }

    /// The tree OID referenced by this commit.
    pub fn tree_id(&self) -> Oid {
        self.tree_id
    }

    /// A name suitable for displaying a detached HEAD state.
    pub fn detached_head_name(&self) -> String {
        format!("HEAD detached at {}", self.short_id())
    }

    /// Compute the diff between this commit and an optional parent commit
    /// using the provided repository.
    pub fn diff(
        &self,
        repo: &git2::Repository,
        parent: Option<&Commit>,
        context_lines: u32,
        ignore_whitespace: bool,
    ) -> Result<Diff> {
        let tree = repo.find_tree(self.tree_id)?;

        let parent_tree = if let Some(p) = parent {
            Some(repo.find_tree(p.tree_id)?)
        } else if let Some(parent_id) = self.parent_ids.first() {
            let parent_commit = repo.find_commit(*parent_id)?;
            Some(parent_commit.tree()?)
        } else {
            None
        };

        let mut opts = git2::DiffOptions::new();
        opts.context_lines(context_lines);
        if ignore_whitespace {
            opts.ignore_whitespace(true);
        }

        let diff = repo.diff_tree_to_tree(
            parent_tree.as_ref(),
            Some(&tree),
            Some(&mut opts),
        )?;

        Ok(Diff::from_git2(&diff))
    }
}

impl std::fmt::Debug for Commit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Commit")
            .field("id", &self.short_id())
            .field("summary", &self.summary)
            .field("author", &self.author.name)
            .finish()
    }
}
