// BM::GitClient — Error types for git operations
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use thiserror::Error;

/// Errors that can occur during git operations.
#[derive(Error, Debug)]
pub enum GitError {
    #[error("Git error: {0}")]
    Git2(#[from] git2::Error),

    #[error("Repository not found: {0}")]
    RepoNotFound(String),

    #[error("Invalid reference: {0}")]
    InvalidReference(String),

    #[error("Invalid commit: {0}")]
    InvalidCommit(String),

    #[error("Merge conflict")]
    MergeConflict,

    #[error("Rebase error: {0}")]
    RebaseError(String),

    #[error("Remote error: {0}")]
    RemoteError(String),

    #[error("LFS error: {0}")]
    LfsError(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, GitError>;
