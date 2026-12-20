// BM::GitClient — Diff wrapper
// Ported from src/git/Diff.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use git2::Oid;

/// Which side of a diff delta to reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffFile { New, Old }

/// A diff delta (one changed file).
#[derive(Debug, Clone)]
pub struct DiffDelta {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub old_id: Oid,
    pub new_id: Oid,
    pub status: DiffStatus,
    pub is_binary: bool,
}

/// Status of a diff delta, mirrors git_delta_t.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffStatus {
    Unmodified, Added, Deleted, Modified, Renamed, Copied,
    Ignored, Untracked, Typechange, Unreadable, Conflicted,
}

impl DiffStatus {
    pub fn from_git2(status: git2::Delta) -> Self {
        match status {
            git2::Delta::Unmodified => Self::Unmodified,
            git2::Delta::Added => Self::Added,
            git2::Delta::Deleted => Self::Deleted,
            git2::Delta::Modified => Self::Modified,
            git2::Delta::Renamed => Self::Renamed,
            git2::Delta::Copied => Self::Copied,
            git2::Delta::Ignored => Self::Ignored,
            git2::Delta::Untracked => Self::Untracked,
            git2::Delta::Typechange => Self::Typechange,
            git2::Delta::Unreadable => Self::Unreadable,
            git2::Delta::Conflicted => Self::Conflicted,
        }
    }

    pub fn char(&self) -> char {
        match self {
            Self::Added | Self::Untracked => 'A',
            Self::Deleted => 'D',
            Self::Modified => 'M',
            Self::Renamed => 'R',
            Self::Copied => 'C',
            Self::Typechange => 'T',
            Self::Conflicted => '!',
            _ => ' ',
        }
    }
}

/// A complete diff containing multiple deltas.
/// This is an eagerly-extracted, owned representation (no lifetimes).
#[derive(Debug, Clone)]
pub struct Diff {
    deltas: Vec<DiffDelta>,
}

impl Diff {
    /// Build a Diff by extracting all delta info from a git2::Diff.
    pub fn from_git2(diff: &git2::Diff<'_>) -> Self {
        let deltas = (0..diff.deltas().len())
            .map(|i| {
                let delta = diff.get_delta(i).unwrap();
                DiffDelta {
                    old_path: delta.old_file().path().map(|p| p.to_string_lossy().to_string()),
                    new_path: delta.new_file().path().map(|p| p.to_string_lossy().to_string()),
                    old_id: delta.old_file().id(),
                    new_id: delta.new_file().id(),
                    status: DiffStatus::from_git2(delta.status()),
                    is_binary: delta.old_file().is_binary() || delta.new_file().is_binary(),
                }
            })
            .collect();
        Self { deltas }
    }

    pub fn count(&self) -> usize { self.deltas.len() }
    pub fn deltas(&self) -> &[DiffDelta] { &self.deltas }
    pub fn delta(&self, index: usize) -> Option<&DiffDelta> { self.deltas.get(index) }

    pub fn is_conflicted(&self) -> bool {
        self.deltas.iter().any(|d| d.status == DiffStatus::Conflicted)
    }

    pub fn name(&self, index: usize) -> Option<&str> {
        self.deltas.get(index).and_then(|d| d.new_path.as_deref().or(d.old_path.as_deref()))
    }
}
