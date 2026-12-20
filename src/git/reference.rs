// BM::GitClient — Reference wrapper
//
// Wraps git2::Reference, ported from src/git/Reference.h/.cpp
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use git2::Oid;

/// The kind of a git reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceKind {
    LocalBranch,
    RemoteBranch,
    Tag,
    Stash,
    Head,
    Other,
}

/// A git reference (branch, tag, etc.)
#[derive(Debug, Clone)]
pub struct Reference {
    /// The fully qualified name (e.g. "refs/heads/main")
    pub qualified_name: String,
    /// The short name (e.g. "main")
    pub short_name: String,
    /// The OID this reference points to (resolved/peeled)
    pub target: Oid,
    /// The kind of reference
    pub kind: ReferenceKind,
}

impl Reference {
    /// Create from a git2 reference.
    pub fn from_git2(reference: &git2::Reference<'_>) -> Option<Self> {
        let qualified_name = reference.name().ok()?.to_string();
        let short_name = reference.shorthand().ok()?.to_string();

        // Resolve to the final target
        let target = reference
            .target()
            .or_else(|| {
                reference
                    .resolve()
                    .ok()
                    .and_then(|r| r.target())
            })?;

        let kind = if qualified_name.starts_with("refs/heads/") {
            ReferenceKind::LocalBranch
        } else if qualified_name.starts_with("refs/remotes/") {
            ReferenceKind::RemoteBranch
        } else if qualified_name.starts_with("refs/tags/") {
            ReferenceKind::Tag
        } else if qualified_name == "refs/stash" {
            ReferenceKind::Stash
        } else if qualified_name == "HEAD" {
            ReferenceKind::Head
        } else {
            ReferenceKind::Other
        };

        Some(Self {
            qualified_name,
            short_name,
            target,
            kind,
        })
    }

    /// Check if this is a tag reference.
    pub fn is_tag(&self) -> bool {
        self.kind == ReferenceKind::Tag
    }

    /// Check if this is a branch (local or remote).
    pub fn is_branch(&self) -> bool {
        matches!(
            self.kind,
            ReferenceKind::LocalBranch | ReferenceKind::RemoteBranch
        )
    }

    /// Check if this is a local branch.
    pub fn is_local_branch(&self) -> bool {
        self.kind == ReferenceKind::LocalBranch
    }

    /// Check if this is a remote tracking branch.
    pub fn is_remote_branch(&self) -> bool {
        self.kind == ReferenceKind::RemoteBranch
    }

    /// Check if this is the stash ref.
    pub fn is_stash(&self) -> bool {
        self.kind == ReferenceKind::Stash
    }

    /// Check if this is HEAD.
    pub fn is_head(&self) -> bool {
        self.kind == ReferenceKind::Head
    }

    /// Get the name suitable for display.
    pub fn display_name(&self) -> &str {
        &self.short_name
    }

    /// Validate that a reference name is valid.
    pub fn is_name_valid(name: &str) -> bool {
        git2::Reference::is_valid_name(&format!("refs/heads/{}", name))
    }
}
