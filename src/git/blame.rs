// BM::GitClient — Blame wrapper
// Ported from src/git/Blame.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;
use super::signature::Signature;
use git2::Oid;

/// A single blame hunk — a range of lines attributed to one commit.
#[derive(Debug, Clone)]
pub struct BlameHunk {
    pub commit_id: Oid,
    pub signature: Signature,
    pub start_line: usize,
    pub line_count: usize,
    pub orig_start_line: usize,
    pub orig_path: Option<String>,
}

/// Blame result for a file.
#[derive(Debug)]
pub struct Blame {
    pub hunks: Vec<BlameHunk>,
}

impl Blame {
    /// Compute blame for a file, optionally starting from a specific commit.
    pub fn file(repo: &git2::Repository, path: &str, from: Option<Oid>) -> Result<Self> {
        let mut opts = git2::BlameOptions::new();
        if let Some(oid) = from {
            opts.newest_commit(oid);
        }
        let blame = repo.blame_file(std::path::Path::new(path), Some(&mut opts))?;
        let mut hunks = Vec::new();
        for i in 0..blame.len() {
            if let Some(hunk) = blame.get_index(i) {
                hunks.push(BlameHunk {
                    commit_id: hunk.final_commit_id(),
                    signature: hunk
                        .final_signature()
                        .map(|s| Signature::from_git2(&s))
                        .unwrap_or_else(|| Signature::now("Uncommitted", "")),
                    start_line: hunk.final_start_line(),
                    line_count: hunk.lines_in_hunk(),
                    orig_start_line: hunk.orig_start_line(),
                    orig_path: hunk.path().map(|p| p.to_string_lossy().to_string()),
                });
            }
        }
        Ok(Self { hunks })
    }
}
