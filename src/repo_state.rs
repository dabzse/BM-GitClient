// BM::GitClient — Cached repository state & background task runner
//
// Prevents per-frame libgit2 recomputation by caching commits, refs, DAG layout,
// working-tree status, virtualized unified/split diff rows, blame lines, and async ops.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::conf::settings::Settings;
use crate::git::branch::Branch;
use crate::git::commit::Commit;
use crate::git::patch::{LineOrigin, Patch};
use crate::git::reference::Reference;
use crate::git::remote::RemoteInfo;
use crate::git::repository::{BlameLine, FileStatusKind, MergeOutcome, WorkingTreeStatus};
use crate::git::stash::StashEntry;
use crate::git::submodule::SubmoduleInfo;
use crate::git::tag::Tag;
use crate::git::word_diff;
use crate::git::Repository;
use crate::ui::commit_graph::CommitGraph;
use crate::ui::syntax::{StyledSpan, SyntaxHighlighter};
use git2::{BranchType, Oid};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

pub const COMMIT_PAGE_SIZE: usize = 500;

/// Kind of ref badge shown on a commit row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefBadgeKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
}

/// A compact branch/tag/HEAD badge attached to a commit OID.
#[derive(Debug, Clone)]
pub struct RefBadge {
    pub name: String,
    pub kind: RefBadgeKind,
}

/// Identifies a file selected in the Working Tree view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingFileTarget {
    pub path: String,
    pub staged: bool,
    pub is_untracked: bool,
}

/// What the main inspector/diff area is currently focused on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectorTarget {
    None,
    WorkingTree,
    Commit(Oid),
    Compare { base: Oid, target: Oid },
}

/// Diff layout mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffViewMode {
    #[default]
    Unified,
    Split,
}

/// Detail panel mode when viewing a committed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailTab {
    #[default]
    Diff,
    Blame,
}

/// Flattened row for virtualized unified diff rendering.
#[derive(Debug, Clone)]
pub enum UnifiedDiffRow {
    HunkHeader { hunk_idx: usize },
    Line { hunk_idx: usize, line_idx: usize },
}

/// One side of a split (side-by-side) diff row.
#[derive(Debug, Clone)]
pub struct SplitSide {
    pub line_idx: usize,
    pub origin: LineOrigin,
    pub lineno: Option<u32>,
}

/// Flattened row for virtualized side-by-side diff rendering.
#[derive(Debug, Clone)]
pub enum SplitDiffRow {
    HunkHeader { hunk_idx: usize },
    LinePair {
        hunk_idx: usize,
        left: Option<SplitSide>,
        right: Option<SplitSide>,
    },
}

/// A Patch paired with pre-computed syntax-highlighted spans, intra-line word diffs,
/// and virtualized row indices.
#[derive(Debug, Clone)]
pub struct HighlightedPatch {
    pub patch: Patch,
    pub hunks: Vec<Vec<Vec<StyledSpan>>>,
    pub word_highlights: Vec<Vec<Vec<Range<usize>>>>,
    pub unified_rows: Vec<UnifiedDiffRow>,
    pub split_rows: Vec<SplitDiffRow>,
}

impl HighlightedPatch {
    pub fn build(patch: Patch, highlighter: &SyntaxHighlighter, dark_mode: bool) -> Self {
        let hunks = highlighter.highlight_patch(&patch, dark_mode);
        let word_highlights = Self::build_word_highlights(&patch);
        let unified_rows = Self::build_unified_rows(&patch);
        let split_rows = Self::build_split_rows(&patch);
        Self {
            patch,
            hunks,
            word_highlights,
            unified_rows,
            split_rows,
        }
    }

    pub fn build_word_highlights(patch: &Patch) -> Vec<Vec<Vec<Range<usize>>>> {
        let mut all_hunks = Vec::with_capacity(patch.hunks.len());
        for hunk in &patch.hunks {
            let lines = &hunk.lines;
            let mut per_line = vec![Vec::new(); lines.len()];
            let mut i = 0;
            while i < lines.len() {
                if lines[i].origin == LineOrigin::Deletion {
                    let del_start = i;
                    while i < lines.len() && lines[i].origin == LineOrigin::Deletion {
                        i += 1;
                    }
                    let del_end = i;
                    let add_start = i;
                    while i < lines.len() && lines[i].origin == LineOrigin::Addition {
                        i += 1;
                    }
                    let add_end = i;

                    let pairs = (del_end - del_start).min(add_end - add_start);
                    for k in 0..pairs {
                        let (old_r, new_r) = word_diff::compute_word_diff(
                            &lines[del_start + k].content,
                            &lines[add_start + k].content,
                        );
                        per_line[del_start + k] = old_r;
                        per_line[add_start + k] = new_r;
                    }
                } else {
                    i += 1;
                }
            }
            all_hunks.push(per_line);
        }
        all_hunks
    }

    pub fn build_unified_rows(patch: &Patch) -> Vec<UnifiedDiffRow> {
        let mut rows = Vec::new();
        for (hunk_idx, hunk) in patch.hunks.iter().enumerate() {
            rows.push(UnifiedDiffRow::HunkHeader { hunk_idx });
            for line_idx in 0..hunk.lines.len() {
                rows.push(UnifiedDiffRow::Line { hunk_idx, line_idx });
            }
        }
        rows
    }

    /// Pair deletions with adjacent additions inside each hunk for side-by-side rendering.
    pub fn build_split_rows(patch: &Patch) -> Vec<SplitDiffRow> {
        let mut rows = Vec::new();
        for (hunk_idx, hunk) in patch.hunks.iter().enumerate() {
            rows.push(SplitDiffRow::HunkHeader { hunk_idx });
            let lines = &hunk.lines;
            let mut i = 0;
            while i < lines.len() {
                match lines[i].origin {
                    LineOrigin::Context | LineOrigin::Header => {
                        rows.push(SplitDiffRow::LinePair {
                            hunk_idx,
                            left: Some(SplitSide {
                                line_idx: i,
                                origin: LineOrigin::Context,
                                lineno: lines[i].old_lineno,
                            }),
                            right: Some(SplitSide {
                                line_idx: i,
                                origin: LineOrigin::Context,
                                lineno: lines[i].new_lineno,
                            }),
                        });
                        i += 1;
                    }
                    LineOrigin::Deletion => {
                        let del_start = i;
                        while i < lines.len() && lines[i].origin == LineOrigin::Deletion {
                            i += 1;
                        }
                        let del_end = i;
                        let add_start = i;
                        while i < lines.len() && lines[i].origin == LineOrigin::Addition {
                            i += 1;
                        }
                        let add_end = i;

                        let pair_count = (del_end - del_start).max(add_end - add_start);
                        for k in 0..pair_count {
                            let left = (del_start + k < del_end).then(|| {
                                let idx = del_start + k;
                                SplitSide {
                                    line_idx: idx,
                                    origin: LineOrigin::Deletion,
                                    lineno: lines[idx].old_lineno,
                                }
                            });
                            let right = (add_start + k < add_end).then(|| {
                                let idx = add_start + k;
                                SplitSide {
                                    line_idx: idx,
                                    origin: LineOrigin::Addition,
                                    lineno: lines[idx].new_lineno,
                                }
                            });
                            rows.push(SplitDiffRow::LinePair {
                                hunk_idx,
                                left,
                                right,
                            });
                        }
                    }
                    LineOrigin::Addition => {
                        rows.push(SplitDiffRow::LinePair {
                            hunk_idx,
                            left: None,
                            right: Some(SplitSide {
                                line_idx: i,
                                origin: LineOrigin::Addition,
                                lineno: lines[i].new_lineno,
                            }),
                        });
                        i += 1;
                    }
                }
            }
        }
        rows
    }
}

/// Cached commit details and all its file patches.
#[derive(Debug, Clone)]
pub struct CachedCommitDetails {
    pub commit: Commit,
    pub commit_id: Oid,
    pub patches: Vec<HighlightedPatch>,
    pub context_lines: u32,
    pub ignore_whitespace: bool,
    pub dark_mode: bool,
}

/// Cached diff for a single working-tree file.
#[derive(Debug, Clone)]
pub struct CachedWorkingFileDiff {
    pub target: WorkingFileTarget,
    pub patch: Option<HighlightedPatch>,
    pub context_lines: u32,
    pub ignore_whitespace: bool,
    pub dark_mode: bool,
}

/// Cached diff comparison between two arbitrary commits (`base_oid -> target_oid`).
#[derive(Debug, Clone)]
pub struct CachedCompareDetails {
    pub base_oid: Oid,
    pub target_oid: Oid,
    pub patches: Vec<HighlightedPatch>,
    pub context_lines: u32,
    pub ignore_whitespace: bool,
    pub dark_mode: bool,
}

/// Decoded RGBA image data ready to upload into an [`egui::TextureHandle`].
#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: usize,
    pub height: usize,
    pub byte_len: usize,
    pub rgba: Vec<u8>,
}

/// Before/after decoded image previews for binary image diffs.
#[derive(Debug, Clone)]
pub struct ImageDiffPair {
    pub old: Option<DecodedImage>,
    pub new: Option<DecodedImage>,
}

pub fn is_supported_image_path(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "tif" | "tiff"))
}

pub fn decode_image_rgba(path: &str, bytes: &[u8]) -> Option<DecodedImage> {
    if bytes.is_empty() {
        return None;
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    if matches!(ext.as_deref(), Some("jpg" | "jpeg")) {
        let mut dec = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(bytes));
        let raw = dec.decode().ok()?;
        let info = dec.info()?;
        let width = usize::from(info.width);
        let height = usize::from(info.height);
        if width == 0 || height == 0 {
            return None;
        }
        let rgba = if raw.len() == width * height * 4 {
            raw
        } else if raw.len() == width * height * 3 {
            raw.chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect()
        } else if raw.len() == width * height {
            raw.iter().flat_map(|&g| [g, g, g, 255]).collect()
        } else {
            return None;
        };
        return Some(DecodedImage {
            width,
            height,
            byte_len: bytes.len(),
            rgba,
        });
    }

    let dyn_img = image::load_from_memory(bytes).ok()?;
    let rgba = dyn_img.to_rgba8();
    let width = rgba.width() as usize;
    let height = rgba.height() as usize;
    if width == 0 || height == 0 {
        return None;
    }
    Some(DecodedImage {
        width,
        height,
        byte_len: bytes.len(),
        rgba: rgba.into_raw(),
    })
}

/// Cached blame lines for a committed file.
#[derive(Debug, Clone)]
pub struct CachedBlame {
    pub commit_id: Oid,
    pub path: String,
    pub lines: Vec<BlameLine>,
    pub min_ts: i64,
    pub max_ts: i64,
}

/// Which fields the Commit History filter bar matches against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommitFilterScope {
    #[default]
    All,
    Message,
    Author,
    Sha,
    BranchOrTag,
    Starred,
}

impl CommitFilterScope {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Message,
        Self::Author,
        Self::Sha,
        Self::BranchOrTag,
        Self::Starred,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Message => "Message",
            Self::Author => "Author",
            Self::Sha => "SHA",
            Self::BranchOrTag => "Branch/Tag",
            Self::Starred => "Starred ★",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::All => "Filter msg, author, SHA, branch…",
            Self::Message => "Filter commit message & body…",
            Self::Author => "Filter author name or email…",
            Self::Sha => "Filter commit SHA…",
            Self::BranchOrTag => "Filter branch or tag name…",
            Self::Starred => "Optional filter in ★ starred…",
        }
    }
}

/// Evaluate whether `commit` matches `raw_query` under `default_scope`.
///
/// Supports explicit prefixes (`msg:`, `author:`, `sha:`, `ref:`, `starred:`).
pub fn commit_matches_filter(
    commit: &Commit,
    refs: Option<&[RefBadge]>,
    is_starred: bool,
    default_scope: CommitFilterScope,
    raw_query: &str,
) -> bool {
    let trimmed = raw_query.trim();
    let (scope, query_lower) = if let Some(rest) = trimmed.strip_prefix("msg:") {
        (CommitFilterScope::Message, rest.trim().to_lowercase())
    } else if let Some(rest) = trimmed.strip_prefix("author:") {
        (CommitFilterScope::Author, rest.trim().to_lowercase())
    } else if let Some(rest) = trimmed.strip_prefix("sha:") {
        (CommitFilterScope::Sha, rest.trim().to_lowercase())
    } else if let Some(rest) = trimmed.strip_prefix("ref:") {
        (CommitFilterScope::BranchOrTag, rest.trim().to_lowercase())
    } else if let Some(rest) = trimmed.strip_prefix("starred:") {
        (CommitFilterScope::Starred, rest.trim().to_lowercase())
    } else {
        (default_scope, trimmed.to_lowercase())
    };

    if scope == CommitFilterScope::Starred && !is_starred {
        return false;
    }
    if query_lower.is_empty() {
        return true;
    }

    let match_msg = || {
        commit.summary().to_lowercase().contains(&query_lower)
            || commit.body().to_lowercase().contains(&query_lower)
    };
    let match_author = || {
        commit.author().name.to_lowercase().contains(&query_lower)
            || commit.author().email.to_lowercase().contains(&query_lower)
    };
    let match_sha = || commit.id().to_string().to_lowercase().contains(&query_lower);
    let match_ref = || {
        refs.is_some_and(|list| {
            list.iter()
                .any(|b| b.name.to_lowercase().contains(&query_lower))
        })
    };

    match scope {
        CommitFilterScope::All | CommitFilterScope::Starred => {
            match_msg() || match_author() || match_sha() || match_ref()
        }
        CommitFilterScope::Message => match_msg(),
        CommitFilterScope::Author => match_author(),
        CommitFilterScope::Sha => match_sha(),
        CommitFilterScope::BranchOrTag => match_ref(),
    }
}

/// Cached snapshot of the currently opened repository.
pub struct RepoSnapshot {
    pub head: Option<Reference>,
    pub head_oid: Option<Oid>,
    pub is_detached: bool,
    pub is_unborn: bool,
    pub repo_state: Option<git2::RepositoryState>,
    pub active_remote: String,

    pub local_branches: Vec<Branch>,
    pub branch_ahead_behind: HashMap<String, (usize, usize)>,
    pub remote_branches: Vec<Branch>,
    pub tags: Vec<Tag>,
    pub remotes: Vec<RemoteInfo>,
    pub stashes: Vec<StashEntry>,
    pub submodules: Vec<SubmoduleInfo>,

    pub commits: Vec<Commit>,
    pub commit_limit: usize,
    pub has_more_commits: bool,
    pub commit_index_by_oid: HashMap<Oid, usize>,
    pub commit_refs: HashMap<Oid, Vec<RefBadge>>,
    pub starred_commits: HashSet<Oid>,
    pub graph: CommitGraph,

    pub working_tree: WorkingTreeStatus,
    pub show_all_branches: bool,
    pub commit_filter: String,
    pub commit_filter_scope: CommitFilterScope,

    pub cached_commit: Option<CachedCommitDetails>,
    pub cached_compare: Option<CachedCompareDetails>,
    pub cached_working_file: Option<CachedWorkingFileDiff>,
    pub cached_blame: Option<CachedBlame>,
}

impl Default for RepoSnapshot {
    fn default() -> Self {
        Self {
            head: None,
            head_oid: None,
            is_detached: false,
            is_unborn: false,
            repo_state: None,
            active_remote: String::new(),
            local_branches: Vec::new(),
            branch_ahead_behind: HashMap::new(),
            remote_branches: Vec::new(),
            tags: Vec::new(),
            remotes: Vec::new(),
            stashes: Vec::new(),
            submodules: Vec::new(),
            commits: Vec::new(),
            commit_limit: COMMIT_PAGE_SIZE,
            has_more_commits: false,
            commit_index_by_oid: HashMap::new(),
            commit_refs: HashMap::new(),
            starred_commits: HashSet::new(),
            graph: CommitGraph::default(),
            working_tree: WorkingTreeStatus::default(),
            show_all_branches: false,
            commit_filter: String::new(),
            commit_filter_scope: CommitFilterScope::All,
            cached_commit: None,
            cached_compare: None,
            cached_working_file: None,
            cached_blame: None,
        }
    }
}

impl RepoSnapshot {
    /// Re-query git state, rebuild the commit graph, and clear stale diff/blame caches.
    pub fn refresh(&mut self, repo: &mut Repository, settings: &Settings) {
        self.head = repo.head().ok();
        self.head_oid = self.head.as_ref().map(|h| h.target);
        self.is_detached = repo.is_head_detached();
        self.is_unborn = repo.is_head_unborn();
        self.repo_state = Some(repo.state());

        self.local_branches = repo.branches(Some(BranchType::Local)).unwrap_or_default();
        self.remote_branches = repo.branches(Some(BranchType::Remote)).unwrap_or_default();
        self.branch_ahead_behind.clear();
        for b in &self.local_branches {
            if let Some(ref up_name) = b.upstream {
                if let Some(up_branch) = self.remote_branches.iter().find(|rb| rb.name == *up_name) {
                    if let Ok(ab) = repo.inner().graph_ahead_behind(b.target, up_branch.target) {
                        self.branch_ahead_behind.insert(b.name.clone(), ab);
                    }
                }
            }
        }
        self.tags = repo.tags().unwrap_or_default();
        self.remotes = repo.remotes().unwrap_or_default();
        if self.active_remote.is_empty()
            || !self.remotes.iter().any(|r| r.name == self.active_remote)
        {
            self.active_remote = repo.preferred_remote();
        }
        self.stashes = repo.stash_list().unwrap_or_default();
        self.submodules = repo.submodules().unwrap_or_default();
        self.working_tree = repo
            .working_tree_status(!settings.hide_untracked)
            .unwrap_or_default();

        let limit = self.commit_limit.max(COMMIT_PAGE_SIZE);
        let all_commits = if self.show_all_branches {
            repo.commits().or_else(|_| repo.head_commits())
        } else {
            repo.head_commits()
        }
        .unwrap_or_default();

        self.has_more_commits = all_commits.len() > limit;
        self.commits = all_commits.into_iter().take(limit).collect();
        self.commit_index_by_oid = self
            .commits
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id(), i))
            .collect();
        self.starred_commits = self
            .commits
            .iter()
            .filter(|c| repo.is_starred(c.id()))
            .map(|c| c.id())
            .collect();

        let mut refs_map: HashMap<Oid, Vec<RefBadge>> = HashMap::new();
        if let Some(head_oid) = self.head_oid {
            if self.is_detached {
                refs_map.entry(head_oid).or_default().push(RefBadge {
                    name: "HEAD".to_string(),
                    kind: RefBadgeKind::Head,
                });
            }
        }
        for b in &self.local_branches {
            refs_map.entry(b.target).or_default().push(RefBadge {
                name: b.name.clone(),
                kind: if b.is_head {
                    RefBadgeKind::Head
                } else {
                    RefBadgeKind::LocalBranch
                },
            });
        }
        for b in &self.remote_branches {
            refs_map.entry(b.target).or_default().push(RefBadge {
                name: b.name.clone(),
                kind: RefBadgeKind::RemoteBranch,
            });
        }
        for t in &self.tags {
            refs_map.entry(t.target).or_default().push(RefBadge {
                name: t.name.clone(),
                kind: RefBadgeKind::Tag,
            });
        }
        self.commit_refs = refs_map;
        self.graph = CommitGraph::build(&self.commits);

        self.cached_commit = None;
        self.cached_compare = None;
        self.cached_working_file = None;
        self.cached_blame = None;
    }

    /// Increase commit display limit and refresh cached commit list/graph.
    pub fn load_more_commits(&mut self, repo: &mut Repository, settings: &Settings, extra: usize) {
        self.commit_limit = self.commit_limit.max(COMMIT_PAGE_SIZE).saturating_add(extra);
        self.refresh(repo, settings);
    }

    /// Return the Commit object matching current HEAD, if present in the loaded slice.
    pub fn head_commit(&self) -> Option<&Commit> {
        self.head_oid
            .and_then(|oid| self.commit_index_by_oid.get(&oid).copied())
            .and_then(|idx| self.commits.get(idx))
    }

    /// Count conflicted files in the working tree.
    pub fn conflict_count(&self) -> usize {
        self.working_tree
            .unstaged
            .iter()
            .filter(|f| f.status == FileStatusKind::Conflicted)
            .count()
    }

    /// Return true if repository is in an ongoing merge, rebase, cherry-pick, or revert state.
    pub fn has_ongoing_state(&self) -> bool {
        !matches!(
            self.repo_state,
            None | Some(git2::RepositoryState::Clean)
        )
    }

    /// Ensure patches for `commit_id` are loaded and syntax-highlighted.
    pub fn ensure_commit_details(
        &mut self,
        repo: &Repository,
        commit_id: Oid,
        settings: &Settings,
        highlighter: &SyntaxHighlighter,
    ) -> Option<&CachedCommitDetails> {
        let needs_reload = match &self.cached_commit {
            Some(c) => {
                c.commit_id != commit_id
                    || c.context_lines != settings.diff.context_lines
                    || c.ignore_whitespace != settings.diff.ignore_whitespace
                    || c.dark_mode != settings.dark_mode
            }
            None => true,
        };

        if needs_reload {
            let commit = repo.find_commit(commit_id).ok()?;
            let patches = repo
                .commit_patches(
                    commit_id,
                    settings.diff.context_lines,
                    settings.diff.ignore_whitespace,
                )
                .ok()?
                .into_iter()
                .map(|p| HighlightedPatch::build(p, highlighter, settings.dark_mode))
                .collect();

            self.cached_commit = Some(CachedCommitDetails {
                commit,
                commit_id,
                patches,
                context_lines: settings.diff.context_lines,
                ignore_whitespace: settings.diff.ignore_whitespace,
                dark_mode: settings.dark_mode,
            });
        }

        self.cached_commit.as_ref()
    }

    /// Ensure patches comparing `base_oid -> target_oid` are cached and highlighted.
    pub fn ensure_compare_details(
        &mut self,
        repo: &Repository,
        base_oid: Oid,
        target_oid: Oid,
        settings: &Settings,
        highlighter: &SyntaxHighlighter,
    ) -> Option<&CachedCompareDetails> {
        let needs_reload = match &self.cached_compare {
            Some(c) => {
                c.base_oid != base_oid
                    || c.target_oid != target_oid
                    || c.context_lines != settings.diff.context_lines
                    || c.ignore_whitespace != settings.diff.ignore_whitespace
                    || c.dark_mode != settings.dark_mode
            }
            None => true,
        };

        if needs_reload {
            let patches = repo
                .compare_commit_patches(
                    base_oid,
                    target_oid,
                    settings.diff.context_lines,
                    settings.diff.ignore_whitespace,
                )
                .ok()?
                .into_iter()
                .map(|p| HighlightedPatch::build(p, highlighter, settings.dark_mode))
                .collect();

            self.cached_compare = Some(CachedCompareDetails {
                base_oid,
                target_oid,
                patches,
                context_lines: settings.diff.context_lines,
                ignore_whitespace: settings.diff.ignore_whitespace,
                dark_mode: settings.dark_mode,
            });
        }

        self.cached_compare.as_ref()
    }

    /// Load decoded before/after image previews for binary image diffs.
    pub fn load_image_diff(
        &self,
        repo: &Repository,
        inspector: &InspectorTarget,
        working_target: Option<&WorkingFileTarget>,
        path: &str,
    ) -> Option<ImageDiffPair> {
        if !is_supported_image_path(path) {
            return None;
        }
        let (old_bytes, new_bytes) = match inspector {
            InspectorTarget::Commit(cid) => {
                let commit = repo.find_commit(*cid).ok()?;
                let old_b = commit
                    .parent_ids()
                    .first()
                    .and_then(|pid| repo.blob_bytes_at(*pid, path));
                let new_b = repo.blob_bytes_at(*cid, path);
                (old_b, new_b)
            }
            InspectorTarget::Compare { base, target } => (
                repo.blob_bytes_at(*base, path),
                repo.blob_bytes_at(*target, path),
            ),
            InspectorTarget::WorkingTree => {
                let target = working_target?;
                if target.staged {
                    (repo.blob_bytes_in_head(path), repo.blob_bytes_in_index(path))
                } else {
                    let old_b = if target.is_untracked {
                        None
                    } else {
                        repo.blob_bytes_in_index(path)
                            .or_else(|| repo.blob_bytes_in_head(path))
                    };
                    let new_b = repo
                        .workdir()
                        .and_then(|wd| std::fs::read(wd.join(path)).ok());
                    (old_b, new_b)
                }
            }
            InspectorTarget::None => return None,
        };

        Some(ImageDiffPair {
            old: old_bytes.as_deref().and_then(|b| decode_image_rgba(path, b)),
            new: new_bytes.as_deref().and_then(|b| decode_image_rgba(path, b)),
        })
    }

    /// Ensure the working-tree patch for `target` is loaded and syntax-highlighted.
    pub fn ensure_working_file_diff(
        &mut self,
        repo: &Repository,
        target: &WorkingFileTarget,
        settings: &Settings,
        highlighter: &SyntaxHighlighter,
    ) -> Option<&CachedWorkingFileDiff> {
        let needs_reload = match &self.cached_working_file {
            Some(c) => {
                &c.target != target
                    || c.context_lines != settings.diff.context_lines
                    || c.ignore_whitespace != settings.diff.ignore_whitespace
                    || c.dark_mode != settings.dark_mode
            }
            None => true,
        };

        if needs_reload {
            let patch = repo
                .working_tree_patch(
                    &target.path,
                    target.staged,
                    target.is_untracked,
                    settings.diff.context_lines,
                    settings.diff.ignore_whitespace,
                )
                .ok()
                .flatten()
                .map(|p| HighlightedPatch::build(p, highlighter, settings.dark_mode));

            self.cached_working_file = Some(CachedWorkingFileDiff {
                target: target.clone(),
                patch,
                context_lines: settings.diff.context_lines,
                ignore_whitespace: settings.diff.ignore_whitespace,
                dark_mode: settings.dark_mode,
            });
        }

        self.cached_working_file.as_ref()
    }

    /// Ensure blame lines for `(commit_id, path)` are loaded.
    pub fn ensure_blame(
        &mut self,
        repo: &Repository,
        commit_id: Oid,
        path: &str,
    ) -> Option<&CachedBlame> {
        let needs_reload = match &self.cached_blame {
            Some(b) => b.commit_id != commit_id || b.path != path,
            None => true,
        };

        if needs_reload {
            let lines = repo.blame_lines(path, commit_id).ok()?;
            let min_ts = lines.iter().map(|l| l.timestamp).min().unwrap_or(0);
            let max_ts = lines.iter().map(|l| l.timestamp).max().unwrap_or(min_ts);
            self.cached_blame = Some(CachedBlame {
                commit_id,
                path: path.to_string(),
                lines,
                min_ts,
                max_ts,
            });
        }

        self.cached_blame.as_ref()
    }
}

/// Kind of background remote task running off the UI thread.
#[derive(Debug, Clone)]
pub enum AsyncTaskKind {
    Fetch {
        git_dir: PathBuf,
        remote: String,
        prune: bool,
    },
    Pull {
        git_dir: PathBuf,
        remote: String,
        rebase: bool,
    },
    Push {
        git_dir: PathBuf,
        remote: String,
        force_with_lease: bool,
        push_tags: bool,
    },
    Clone {
        url: String,
        dest: PathBuf,
        bare: bool,
    },
    CheckoutPr {
        git_dir: PathBuf,
        remote: String,
        remote_ref: String,
        local_branch: String,
    },
}

impl AsyncTaskKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Fetch { prune: true, .. } => "Fetching & pruning…",
            Self::Fetch { .. } => "Fetching…",
            Self::Pull { rebase: true, .. } => "Pulling (rebase)…",
            Self::Pull { .. } => "Pulling…",
            Self::Push {
                push_tags: true, ..
            } => "Pushing tags…",
            Self::Push {
                force_with_lease: true,
                ..
            } => "Force pushing…",
            Self::Push { .. } => "Pushing…",
            Self::Clone { .. } => "Cloning…",
            Self::CheckoutPr { .. } => "Checking out PR/MR…",
        }
    }

    pub fn git_dir(&self) -> Option<&PathBuf> {
        match self {
            Self::Fetch { git_dir, .. }
            | Self::Pull { git_dir, .. }
            | Self::Push { git_dir, .. }
            | Self::CheckoutPr { git_dir, .. } => Some(git_dir),
            Self::Clone { .. } => None,
        }
    }
}

/// Result returned from a background remote task.
pub struct AsyncTaskResult {
    pub kind: AsyncTaskKind,
    pub outcome: Result<String, String>,
    pub had_conflicts: bool,
}

/// Active background network task handle.
pub struct PendingAsyncTask {
    pub kind: AsyncTaskKind,
    pub receiver: mpsc::Receiver<AsyncTaskResult>,
}

impl PendingAsyncTask {
    pub fn spawn_fetch(
        git_dir: PathBuf,
        remote: String,
        prune: bool,
        auth: Option<(String, String)>,
    ) -> Self {
        let kind = AsyncTaskKind::Fetch {
            git_dir: git_dir.clone(),
            remote: remote.clone(),
            prune,
        };
        Self::spawn_repo_op(kind, git_dir, move |repo| {
            let suffix = if prune { " (pruned)" } else { "" };
            let res = repo
                .fetch_with_auth(&remote, prune, auth)
                .map(|()| format!("Fetched from {}{}", remote, suffix))
                .map_err(|e| format!("Fetch failed: {}", e));
            (res, false)
        })
    }

    pub fn spawn_pull(
        git_dir: PathBuf,
        remote: String,
        rebase: bool,
        auth: Option<(String, String)>,
    ) -> Self {
        let kind = AsyncTaskKind::Pull {
            git_dir: git_dir.clone(),
            remote: remote.clone(),
            rebase,
        };
        Self::spawn_repo_op(kind, git_dir, move |repo| {
            let outcome = if rebase {
                repo.pull_rebase_with_auth(&remote, auth)
            } else {
                repo.pull_smart_with_auth(&remote, auth)
            };
            match outcome {
                Ok(MergeOutcome::UpToDate) => (Ok("Already up to date".to_string()), false),
                Ok(MergeOutcome::FastForward(oid)) => {
                    let s = oid.to_string();
                    (Ok(format!("Fast-forwarded to {}", &s[..7.min(s.len())])), false)
                }
                Ok(MergeOutcome::Merged(oid)) => {
                    let s = oid.to_string();
                    let verb = if rebase {
                        "Rebased onto remote"
                    } else {
                        "Merged remote changes"
                    };
                    (Ok(format!("{} ({})", verb, &s[..7.min(s.len())])), false)
                }
                Ok(MergeOutcome::Conflicts(files)) => (
                    Err(format!(
                        "Pull conflicts in {} file(s): {} — resolve conflicts and commit",
                        files.len(),
                        files.join(", ")
                    )),
                    true,
                ),
                Err(e) => (Err(format!("Pull failed: {}", e)), false),
            }
        })
    }

    pub fn spawn_push(
        git_dir: PathBuf,
        remote: String,
        force_with_lease: bool,
        push_tags: bool,
        auth: Option<(String, String)>,
    ) -> Self {
        let kind = AsyncTaskKind::Push {
            git_dir: git_dir.clone(),
            remote: remote.clone(),
            force_with_lease,
            push_tags,
        };
        Self::spawn_repo_op(kind, git_dir, move |repo| {
            let res = repo
                .push_current_branch_ext_with_auth(&remote, force_with_lease, push_tags, auth)
                .map_err(|e| format!("Push failed: {}", e));
            (res, false)
        })
    }

    pub fn spawn_clone(
        url: String,
        dest: PathBuf,
        bare: bool,
        auth: Option<(String, String)>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let kind = AsyncTaskKind::Clone {
            url: url.clone(),
            dest: dest.clone(),
            bare,
        };
        let kind_clone = kind.clone();
        std::thread::spawn(move || {
            let outcome = Repository::clone_with_auth(&url, &dest, bare, auth)
                .map(|_| format!("Cloned into {}", dest.display()))
                .map_err(|e| format!("Clone failed: {}", e));
            let _ = tx.send(AsyncTaskResult {
                kind: kind_clone,
                outcome,
                had_conflicts: false,
            });
        });
        Self { kind, receiver: rx }
    }

    pub fn spawn_checkout_pr(
        git_dir: PathBuf,
        remote: String,
        remote_ref: String,
        local_branch: String,
        auth: Option<(String, String)>,
    ) -> Self {
        let kind = AsyncTaskKind::CheckoutPr {
            git_dir: git_dir.clone(),
            remote: remote.clone(),
            remote_ref: remote_ref.clone(),
            local_branch: local_branch.clone(),
        };
        Self::spawn_repo_op(kind, git_dir, move |repo| {
            let res = repo
                .checkout_pr_ref_with_auth(&remote, &remote_ref, &local_branch, auth)
                .map(|branch| format!("Checked out '{}'", branch))
                .map_err(|e| format!("PR/MR checkout failed: {}", e));
            (res, false)
        })
    }

    fn spawn_repo_op<F>(kind: AsyncTaskKind, git_dir: PathBuf, op: F) -> Self
    where
        F: FnOnce(&Repository) -> (Result<String, String>, bool) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let kind_clone = kind.clone();
        std::thread::spawn(move || {
            let (outcome, had_conflicts) = match Repository::open(&git_dir) {
                Ok(repo) => op(&repo),
                Err(e) => (Err(format!("Cannot reopen repository: {}", e)), false),
            };
            let _ = tx.send(AsyncTaskResult {
                kind: kind_clone,
                outcome,
                had_conflicts,
            });
        });
        Self { kind, receiver: rx }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::DiffStatus;
    use crate::git::patch::{Hunk, LineStats, PatchLine};

    #[test]
    fn split_diff_pairing_pairs_deletions_and_additions() {
        let patch = Patch {
            path: "demo.rs".to_string(),
            status: DiffStatus::Modified,
            is_binary: false,
            stats: LineStats {
                additions: 2,
                deletions: 1,
            },
            hunks: vec![Hunk {
                header: "@@ -1,3 +1,4 @@".to_string(),
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 4,
                lines: vec![
                    PatchLine {
                        origin: LineOrigin::Context,
                        content: "fn main() {\n".to_string(),
                        old_lineno: Some(1),
                        new_lineno: Some(1),
                    },
                    PatchLine {
                        origin: LineOrigin::Deletion,
                        content: "    let x = 1;\n".to_string(),
                        old_lineno: Some(2),
                        new_lineno: None,
                    },
                    PatchLine {
                        origin: LineOrigin::Addition,
                        content: "    let x = 2;\n".to_string(),
                        old_lineno: None,
                        new_lineno: Some(2),
                    },
                    PatchLine {
                        origin: LineOrigin::Addition,
                        content: "    let y = 3;\n".to_string(),
                        old_lineno: None,
                        new_lineno: Some(3),
                    },
                    PatchLine {
                        origin: LineOrigin::Context,
                        content: "}\n".to_string(),
                        old_lineno: Some(3),
                        new_lineno: Some(4),
                    },
                ],
            }],
        };

        let split = HighlightedPatch::build_split_rows(&patch);
        // Header + ctx + paired(del+add) + unpaired(None+add) + ctx = 5 rows
        assert_eq!(split.len(), 5);
        match &split[2] {
            SplitDiffRow::LinePair { left, right, .. } => {
                assert_eq!(left.as_ref().unwrap().origin, LineOrigin::Deletion);
                assert_eq!(right.as_ref().unwrap().origin, LineOrigin::Addition);
            }
            other => panic!("Expected paired row at index 2, got {:?}", other),
        }
        match &split[3] {
            SplitDiffRow::LinePair { left, right, .. } => {
                assert!(left.is_none());
                assert_eq!(right.as_ref().unwrap().lineno, Some(3));
            }
            other => panic!("Expected right-only row at index 3, got {:?}", other),
        }

        // Word-level diff highlights "1" vs "2" on paired lines cleanly.
        let wh = HighlightedPatch::build_word_highlights(&patch);
        assert_eq!(wh[0][1], vec![12..13]);
        assert_eq!(wh[0][2], vec![12..13]);
        assert!(wh[0][3].is_empty());
    }

    #[test]
    fn decode_png_image_bytes_round_trip() {
        let img = image::RgbaImage::from_fn(2, 2, |x, _| {
            if x == 0 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 255, 0, 255])
            }
        });
        let mut encoded = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut std::io::Cursor::new(&mut encoded), image::ImageFormat::Png)
            .unwrap();

        assert!(is_supported_image_path("assets/logo.PNG"));
        assert!(!is_supported_image_path("src/main.rs"));

        let decoded = decode_image_rgba("assets/logo.PNG", &encoded).unwrap();
        assert_eq!(decoded.width, 2);
        assert_eq!(decoded.height, 2);
        assert_eq!(&decoded.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&decoded.rgba[4..8], &[0, 255, 0, 255]);
    }

    #[test]
    fn commit_filter_matches_scopes_and_prefixes() {
        let base = std::env::temp_dir().join(format!(
            "bm_git_filter_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let raw_repo = git2::Repository::init(&base).unwrap();
        let tree_oid = {
            let mut idx = raw_repo.index().unwrap();
            idx.write_tree().unwrap()
        };
        let tree = raw_repo.find_tree(tree_oid).unwrap();
        let sig = git2::Signature::now("Alice Dev", "alice@example.com").unwrap();
        let oid = raw_repo
            .commit(
                Some("HEAD"),
                &sig,
                &sig,
                "feat: add commit filter\n\nDetailed body mentioning performance",
                &tree,
                &[],
            )
            .unwrap();
        let git2_commit = raw_repo.find_commit(oid).unwrap();
        let commit = Commit::from_git2(&git2_commit);
        let sha_prefix = &oid.to_string()[..10];
        let badges = vec![RefBadge {
            name: "feature/filter".to_string(),
            kind: RefBadgeKind::LocalBranch,
        }];

        // Matches body, email, full SHA, and branch ref in All mode
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "performance"));
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "alice@example"));
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, sha_prefix));
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "feature/filter"));

        // Prefix scopes restrict matching cleanly
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "author:alice"));
        assert!(!commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "author:performance"));
        assert!(commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "ref:feature"));
        assert!(!commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::All, "msg:alice"));

        // Starred scope filters strictly by is_starred
        assert!(!commit_matches_filter(&commit, Some(&badges), false, CommitFilterScope::Starred, ""));
        assert!(commit_matches_filter(&commit, Some(&badges), true, CommitFilterScope::Starred, ""));

        let _ = std::fs::remove_dir_all(&base);
    }
}
