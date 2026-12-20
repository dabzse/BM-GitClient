// BM::GitClient — LFS support
// Ported from Repository.cpp LFS methods
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::{GitError, Result};
use std::path::Path;
use std::process::Command;

/// Git LFS operations — wraps the git-lfs CLI tool.
pub struct Lfs;

impl Lfs {
    /// Check if LFS is initialized in the repository.
    pub fn is_initialized(workdir: &Path) -> bool {
        Command::new("git")
            .args(["lfs", "env"])
            .current_dir(workdir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    /// Initialize LFS in the repository.
    pub fn initialize(workdir: &Path) -> Result<()> {
        let output = Command::new("git").args(["lfs", "install"])
            .current_dir(workdir).output()?;
        if !output.status.success() {
            return Err(GitError::LfsError(String::from_utf8_lossy(&output.stderr).to_string()));
        }
        Ok(())
    }

    /// Get LFS tracked patterns.
    pub fn tracked(workdir: &Path) -> Result<Vec<String>> {
        let output = Command::new("git").args(["lfs", "track"])
            .current_dir(workdir).output()?;
        if !output.status.success() { return Ok(Vec::new()); }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let patterns: Vec<String> = stdout.lines()
            .filter(|l| l.starts_with("    "))
            .map(|l| l.trim().split_whitespace().next().unwrap_or("").to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Ok(patterns)
    }

    /// Check if git-lfs is available on the system.
    pub fn is_available() -> bool {
        Command::new("git").args(["lfs", "version"]).output()
            .map(|o| o.status.success()).unwrap_or(false)
    }
}
