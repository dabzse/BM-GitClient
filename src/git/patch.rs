// BM::GitClient — Patch wrapper
// Ported from src/git/Patch.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::diff::DiffStatus;

/// Line statistics for a patch.
#[derive(Debug, Clone, Copy, Default)]
pub struct LineStats {
    pub additions: usize,
    pub deletions: usize,
}

/// Origin character for a diff line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineOrigin { Context, Addition, Deletion, Header }

impl LineOrigin {
    pub fn from_char(c: char) -> Self {
        match c {
            '+' => Self::Addition,
            '-' => Self::Deletion,
            'H' | 'F' => Self::Header,
            _ => Self::Context,
        }
    }
    pub fn char(&self) -> char {
        match self { Self::Addition => '+', Self::Deletion => '-', Self::Header => 'H', Self::Context => ' ' }
    }
}

/// A single line in a hunk.
#[derive(Debug, Clone)]
pub struct PatchLine {
    pub origin: LineOrigin,
    pub content: String,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
}

/// A hunk within a patch.
#[derive(Debug, Clone)]
pub struct Hunk {
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<PatchLine>,
}

/// A patch representing changes to a single file.
#[derive(Debug, Clone)]
pub struct Patch {
    pub path: String,
    pub status: DiffStatus,
    pub is_binary: bool,
    pub stats: LineStats,
    pub hunks: Vec<Hunk>,
}

impl Patch {
    /// Build a Patch from a git2::Patch.
    pub fn from_git2(patch: &git2::Patch<'_>, status: DiffStatus) -> Option<Self> {
        let path = patch.delta().new_file().path()
            .or_else(|| patch.delta().old_file().path())
            .map(|p| p.to_string_lossy().to_string())?;
        let is_binary = patch.delta().old_file().is_binary() || patch.delta().new_file().is_binary();
        let (_, additions, deletions) = patch.line_stats().ok()?;
        let stats = LineStats { additions, deletions };

        let mut hunks = Vec::new();
        for hunk_idx in 0..patch.num_hunks() {
            let (hunk, _) = patch.hunk(hunk_idx).ok()?;
            let header = std::str::from_utf8(hunk.header()).unwrap_or("").to_string();
            let num_lines = patch.num_lines_in_hunk(hunk_idx).ok()?;
            let mut lines = Vec::with_capacity(num_lines);
            for line_idx in 0..num_lines {
                if let Ok(line) = patch.line_in_hunk(hunk_idx, line_idx) {
                    lines.push(PatchLine {
                        origin: LineOrigin::from_char(line.origin()),
                        content: String::from_utf8_lossy(line.content()).to_string(),
                        old_lineno: line.old_lineno(),
                        new_lineno: line.new_lineno(),
                    });
                }
            }
            hunks.push(Hunk {
                header, old_start: hunk.old_start(), old_lines: hunk.old_lines(),
                new_start: hunk.new_start(), new_lines: hunk.new_lines(), lines,
            });
        }
        Some(Self { path, status, is_binary, stats, hunks })
    }

    /// Build a Patch from a `git2::Diff` at the given delta index.
    pub fn from_diff(diff: &git2::Diff<'_>, delta_idx: usize) -> Option<Self> {
        let delta = diff.get_delta(delta_idx)?;
        let status = DiffStatus::from_git2(delta.status());
        let patch = git2::Patch::from_diff(diff, delta_idx).ok()??;
        Self::from_git2(&patch, status)
    }

    /// Build a synthetic Patch for an untracked file in the working directory.
    pub fn from_untracked_bytes(path: &str, bytes: &[u8]) -> Self {
        let is_binary = bytes.iter().take(8192).any(|&b| b == 0);
        if is_binary {
            return Self {
                path: path.to_string(),
                status: DiffStatus::Untracked,
                is_binary: true,
                stats: LineStats::default(),
                hunks: Vec::new(),
            };
        }

        let text = String::from_utf8_lossy(bytes);
        let raw_lines: Vec<&str> = text.lines().collect();
        let line_count = raw_lines.len() as u32;
        let lines = raw_lines
            .into_iter()
            .enumerate()
            .map(|(i, l)| PatchLine {
                origin: LineOrigin::Addition,
                content: format!("{}\n", l),
                old_lineno: None,
                new_lineno: Some((i + 1) as u32),
            })
            .collect::<Vec<_>>();

        let hunks = if line_count == 0 {
            Vec::new()
        } else {
            vec![Hunk {
                header: format!("@@ -0,0 +1,{} @@ (untracked)", line_count),
                old_start: 0,
                old_lines: 0,
                new_start: 1,
                new_lines: line_count,
                lines,
            }]
        };

        Self {
            path: path.to_string(),
            status: DiffStatus::Untracked,
            is_binary: false,
            stats: LineStats {
                additions: line_count as usize,
                deletions: 0,
            },
            hunks,
        }
    }

    /// Serialize a single hunk as a valid unified diff suitable for `git2::Repository::apply`.
    /// When `reverse` is true, additions and deletions are swapped so the hunk can be
    /// unstaged from the index or reverted from the working tree.
    pub fn hunk_to_unified_diff(path: &str, hunk: &Hunk, reverse: bool) -> String {
        let (old_start, old_lines, new_start, new_lines) = if reverse {
            (hunk.new_start, hunk.new_lines, hunk.old_start, hunk.old_lines)
        } else {
            (hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines)
        };

        let mut out = format!(
            "diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -{},{} +{},{} @@\n",
            old_start,
            old_lines,
            new_start,
            new_lines,
            p = path
        );

        for line in &hunk.lines {
            let prefix = match (line.origin, reverse) {
                (LineOrigin::Addition, false) | (LineOrigin::Deletion, true) => '+',
                (LineOrigin::Deletion, false) | (LineOrigin::Addition, true) => '-',
                (LineOrigin::Context, _) => ' ',
                (LineOrigin::Header, _) => continue,
            };
            out.push(prefix);
            out.push_str(&line.content);
            if !line.content.ends_with('\n') {
                out.push('\n');
                out.push_str("\\ No newline at end of file\n");
            }
        }
        out
    }

    /// Serialize only `selected_indices` from `hunk` into a valid unified diff patch.
    ///
    /// Unselected deletions stay as context when `reverse == false`; unselected additions
    /// stay as context when `reverse == true` (unstage / discard).
    pub fn partial_lines_to_unified_diff(
        path: &str,
        hunk: &Hunk,
        selected_indices: &std::collections::BTreeSet<usize>,
        reverse: bool,
    ) -> Option<String> {
        let mut emitted: Vec<(char, &str)> = Vec::with_capacity(hunk.lines.len());
        let mut old_count: u32 = 0;
        let mut new_count: u32 = 0;
        let mut has_changes = false;

        for (idx, line) in hunk.lines.iter().enumerate() {
            let selected = selected_indices.contains(&idx);
            match (line.origin, reverse) {
                (LineOrigin::Header, _) => continue,
                (LineOrigin::Context, _) => {
                    emitted.push((' ', &line.content));
                    old_count += 1;
                    new_count += 1;
                }
                (LineOrigin::Addition, false) => {
                    if selected {
                        emitted.push(('+', &line.content));
                        new_count += 1;
                        has_changes = true;
                    }
                }
                (LineOrigin::Deletion, false) => {
                    if selected {
                        emitted.push(('-', &line.content));
                        old_count += 1;
                        has_changes = true;
                    } else {
                        emitted.push((' ', &line.content));
                        old_count += 1;
                        new_count += 1;
                    }
                }
                (LineOrigin::Addition, true) => {
                    if selected {
                        emitted.push(('-', &line.content));
                        old_count += 1;
                        has_changes = true;
                    } else {
                        emitted.push((' ', &line.content));
                        old_count += 1;
                        new_count += 1;
                    }
                }
                (LineOrigin::Deletion, true) => {
                    if selected {
                        emitted.push(('+', &line.content));
                        new_count += 1;
                        has_changes = true;
                    }
                }
            }
        }

        if !has_changes {
            return None;
        }

        let base_start = if reverse { hunk.new_start } else { hunk.old_start };
        let out_old_start = if old_count == 0 { 0 } else { base_start.max(1) };
        let out_new_start = if new_count == 0 { 0 } else { base_start.max(1) };

        let mut out = format!(
            "diff --git a/{p} b/{p}\n--- a/{p}\n+++ b/{p}\n@@ -{},{} +{},{} @@\n",
            out_old_start,
            old_count,
            out_new_start,
            new_count,
            p = path
        );
        for (prefix, content) in emitted {
            out.push(prefix);
            out.push_str(content);
            if !content.ends_with('\n') {
                out.push('\n');
                out.push_str("\\ No newline at end of file\n");
            }
        }
        Some(out)
    }
}
