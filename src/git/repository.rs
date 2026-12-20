// BM::GitClient — Repository wrapper
// Ported from src/git/Repository.h/.cpp — the central git abstraction.
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::blame::Blame;
use super::branch::Branch;
use super::commit::Commit;
use super::config::Config;
use super::error::{GitError, Result};
use super::index::Index;
use super::patch::{Hunk, Patch};
use super::reference::Reference;
use super::remote::{Remote, RemoteInfo};
use super::revwalk::RevWalk;
use super::signature::Signature;
use super::stash::{Stash, StashEntry};
use super::submodule::{Submodule, SubmoduleInfo};
use super::tag::Tag;

use git2::{BranchType, Oid, StatusOptions};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Status of a file in the working directory or index.
#[derive(Debug, Clone)]
pub struct FileStatus {
    pub path: String,
    pub status: FileStatusKind,
}

/// Separated staged and unstaged working tree file statuses.
#[derive(Debug, Clone, Default)]
pub struct WorkingTreeStatus {
    pub staged: Vec<FileStatus>,
    pub unstaged: Vec<FileStatus>,
}

impl WorkingTreeStatus {
    pub fn is_clean(&self) -> bool {
        self.staged.is_empty() && self.unstaged.is_empty()
    }

    pub fn total_count(&self) -> usize {
        self.staged.len() + self.unstaged.len()
    }
}

/// Outcome of a branch merge operation.
#[derive(Debug, Clone)]
pub enum MergeOutcome {
    UpToDate,
    FastForward(Oid),
    Merged(Oid),
    Conflicts(Vec<String>),
}

/// Which side to keep when resolving a merge/rebase conflict.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictSide {
    Ours,
    Theirs,
}

/// A single annotated line for the Blame view.
#[derive(Debug, Clone)]
pub struct BlameLine {
    pub line_no: usize,
    pub commit_id: Oid,
    pub short_id: String,
    pub author: String,
    pub date: String,
    pub timestamp: i64,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatusKind {
    New, Modified, Deleted, Renamed, Typechange, Conflicted, Ignored, Untracked,
}

/// The central repository abstraction wrapping git2::Repository.
pub struct Repository {
    inner: git2::Repository,
    starred_commits: HashSet<Oid>,
}

impl Repository {
    // Construction

    /// Open an existing repository at the given path.
    pub fn open(path: &Path) -> Result<Self> {
        let repo = git2::Repository::open(path)?;
        let starred = Self::load_starred(&repo);
        Ok(Self { inner: repo, starred_commits: starred })
    }

    /// Open, searching parent directories for a repo.
    pub fn discover(path: &Path) -> Result<Self> {
        let repo = git2::Repository::discover(path)?;
        let starred = Self::load_starred(&repo);
        Ok(Self { inner: repo, starred_commits: starred })
    }

    /// Initialize a new repository.
    pub fn init(path: &Path, bare: bool) -> Result<Self> {
        let repo = if bare {
            git2::Repository::init_bare(path)?
        } else {
            git2::Repository::init(path)?
        };
        Ok(Self { inner: repo, starred_commits: HashSet::new() })
    }

    /// Clone a remote repository.
    pub fn clone(url: &str, path: &Path, bare: bool) -> Result<Self> {
        Self::clone_with_auth(url, path, bare, None)
    }

    /// Clone a remote repository with optional explicit credentials.
    pub fn clone_with_auth(
        url: &str,
        path: &Path,
        bare: bool,
        auth: Option<(String, String)>,
    ) -> Result<Self> {
        let repo = Remote::clone_repo_with_auth(url, path, bare, None, auth)?;
        Ok(Self { inner: repo, starred_commits: HashSet::new() })
    }

    // Paths

    /// The .git directory.
    pub fn git_dir(&self) -> &Path { self.inner.path() }

    /// The working directory (None for bare repos).
    pub fn workdir(&self) -> Option<&Path> { self.inner.workdir() }

    /// Whether this is a bare repository.
    pub fn is_bare(&self) -> bool { self.inner.is_bare() }

    /// App-specific config directory inside .git.
    pub fn app_dir(&self) -> PathBuf { self.git_dir().join("bm-git-client") }

    // Config

    /// Get the git config for this repository.
    pub fn config(&self) -> Result<Config> {
        let config = self.inner.config()?;
        Ok(Config::from_git2(config))
    }

    // HEAD

    /// Get the HEAD reference.
    pub fn head(&self) -> Result<Reference> {
        let head = self.inner.head()?;
        Reference::from_git2(&head).ok_or_else(|| GitError::InvalidReference("HEAD".into()))
    }

    /// Check if HEAD is unborn (no commits yet).
    pub fn is_head_unborn(&self) -> bool { self.inner.is_empty().unwrap_or(true) }

    /// Check if HEAD is detached.
    pub fn is_head_detached(&self) -> bool { self.inner.head_detached().unwrap_or(false) }

    /// Get the default commit message (e.g. during merge).
    pub fn message(&self) -> Option<String> { self.inner.message().ok() }

    // Signature

    /// Get the default signature from git config.
    pub fn default_signature(&self) -> Result<Signature> {
        let sig = self.inner.signature()?;
        Ok(Signature::from_git2(&sig))
    }

    // References

    /// List all references.
    pub fn references(&self) -> Result<Vec<Reference>> {
        let refs = self.inner.references()?;
        Ok(refs.filter_map(|r| r.ok()).filter_map(|r| Reference::from_git2(&r)).collect())
    }

    /// Lookup a reference by name.
    pub fn lookup_reference(&self, name: &str) -> Result<Reference> {
        let r = self.inner.find_reference(name)?;
        Reference::from_git2(&r).ok_or_else(|| GitError::InvalidReference(name.into()))
    }

    // Branches

    /// List branches (local, remote, or all).
    pub fn branches(&self, filter: Option<BranchType>) -> Result<Vec<Branch>> {
        let branches = self.inner.branches(filter)?;
        Ok(branches.filter_map(|b| {
            let (branch, bt) = b.ok()?;
            Branch::from_git2(&branch, bt)
        }).collect())
    }

    /// Create a new local branch.
    pub fn create_branch(&self, name: &str, target: Oid, force: bool) -> Result<Branch> {
        let commit = self.inner.find_commit(target)?;
        let branch = self.inner.branch(name, &commit, force)?;
        Branch::from_git2(&branch, BranchType::Local)
            .ok_or_else(|| GitError::InvalidReference(name.into()))
    }

    /// Checkout an existing local branch safely.
    pub fn checkout_branch(&self, name: &str) -> Result<()> {
        let branch = self.inner.find_branch(name, BranchType::Local)?;
        let reference = branch.into_reference();
        let refname = reference
            .name()
            .ok()
            .ok_or_else(|| GitError::InvalidReference(name.into()))?
            .to_string();
        let obj = reference.peel(git2::ObjectType::Commit)?;
        let mut opts = git2::build::CheckoutBuilder::new();
        opts.safe();
        self.inner.checkout_tree(&obj, Some(&mut opts))?;
        self.inner.set_head(&refname)?;
        Ok(())
    }

    /// Checkout a specific commit (detached HEAD).
    pub fn checkout_commit(&self, oid: Oid) -> Result<()> {
        let obj = self.inner.find_object(oid, Some(git2::ObjectType::Commit))?;
        let mut opts = git2::build::CheckoutBuilder::new();
        opts.safe();
        self.inner.checkout_tree(&obj, Some(&mut opts))?;
        self.inner.set_head_detached(oid)?;
        Ok(())
    }

    /// Checkout a remote branch (e.g. `origin/main`) as a local tracking branch.
    pub fn checkout_remote_branch(&self, remote_branch_name: &str) -> Result<String> {
        let local_name = remote_branch_name
            .split_once('/')
            .map(|(_, b)| b)
            .unwrap_or(remote_branch_name);
        if local_name.is_empty() || local_name == "HEAD" {
            return Err(GitError::InvalidReference(remote_branch_name.to_string()));
        }

        if self.inner.find_branch(local_name, BranchType::Local).is_err() {
            let remote_branch = self
                .inner
                .find_branch(remote_branch_name, BranchType::Remote)?;
            let target_commit = remote_branch.get().peel_to_commit()?;
            let mut local_branch = self.inner.branch(local_name, &target_commit, false)?;
            local_branch.set_upstream(Some(remote_branch_name))?;
        }

        self.checkout_branch(local_name)?;
        Ok(local_name.to_string())
    }

    /// Fetch a PR/MR ref (e.g. `refs/pull/42/head`) and check it out onto `local_branch`.
    pub fn checkout_pr_ref_with_auth(
        &self,
        remote_name: &str,
        remote_ref: &str,
        local_branch: &str,
        auth: Option<(String, String)>,
    ) -> Result<String> {
        Remote::fetch_refspecs_with_auth(&self.inner, remote_name, &[remote_ref], None, auth)?;
        let target_commit = self.inner.find_reference("FETCH_HEAD")?.peel_to_commit()?;
        let is_current = self
            .inner
            .head()
            .ok()
            .and_then(|h| h.shorthand().ok().map(|s| s == local_branch))
            .unwrap_or(false);
        if is_current {
            if target_commit.id() != self.inner.head()?.peel_to_commit()?.id() {
                let mut opts = git2::build::CheckoutBuilder::new();
                opts.safe();
                self.inner.checkout_tree(target_commit.as_object(), Some(&mut opts))?;
                self.inner.reference(
                    &format!("refs/heads/{}", local_branch),
                    target_commit.id(),
                    true,
                    "Update checked-out PR branch",
                )?;
            }
        } else {
            self.inner.branch(local_branch, &target_commit, true)?;
            self.checkout_branch(local_branch)?;
        }
        Ok(local_branch.to_string())
    }

    /// Delete a local branch.
    pub fn delete_branch(&self, name: &str) -> Result<()> {
        Branch::delete(&self.inner, name, BranchType::Local)
    }

    /// Rename a local branch.
    pub fn rename_branch(&self, old_name: &str, new_name: &str) -> Result<()> {
        Branch::rename(&self.inner, old_name, new_name, false)
    }

    // Commits

    /// Lookup a commit by OID.
    pub fn find_commit(&self, id: Oid) -> Result<Commit> {
        let commit = self.inner.find_commit(id)?;
        Ok(Commit::from_git2(&commit))
    }

    /// Create a new commit on HEAD (handling merge/cherry-pick/revert/rebase state cleanly).
    pub fn commit(&self, message: &str, author: &Signature, committer: &Signature) -> Result<Oid> {
        let a = author.to_git2()?;
        let c = committer.to_git2()?;
        let state = self.state();

        if matches!(
            state,
            git2::RepositoryState::Rebase
                | git2::RepositoryState::RebaseInteractive
                | git2::RepositoryState::RebaseMerge
        ) {
            let mut rb = self.inner.open_rebase(None)?;
            let step_oid = rb.commit(Some(&a), &c, Some(message))?;
            while let Some(next_step) = rb.next() {
                match next_step {
                    Ok(_) => {
                        if rb.commit(None, &c, None).is_err()
                            && self
                                .inner
                                .index()
                                .map(|idx| idx.has_conflicts())
                                .unwrap_or(false)
                        {
                            return Err(GitError::Other(
                                "Rebase continued, but a later commit hit conflicts — resolve and commit again"
                                    .into(),
                            ));
                        }
                    }
                    Err(e) => {
                        if self
                            .inner
                            .index()
                            .map(|idx| idx.has_conflicts())
                            .unwrap_or(false)
                        {
                            return Err(GitError::Other(
                                "Next rebase step has conflicts — resolve and commit again".into(),
                            ));
                        }
                        return Err(e.into());
                    }
                }
            }
            rb.finish(Some(&c))?;
            let final_oid = self
                .inner
                .head()
                .ok()
                .and_then(|h| h.target())
                .unwrap_or(step_oid);
            return Ok(final_oid);
        }

        let mut index = self.inner.index()?;
        let tree_id = index.write_tree()?;
        let tree = self.inner.find_tree(tree_id)?;
        let mut parent_ids: Vec<Oid> = Vec::new();
        if let Ok(head) = self.inner.head() {
            if let Some(target) = head.target() {
                parent_ids.push(target);
            }
        }
        if matches!(state, git2::RepositoryState::Merge) {
            if let Ok(merge_head) = std::fs::read_to_string(self.inner.path().join("MERGE_HEAD")) {
                for line in merge_head.lines() {
                    if let Ok(oid) = Oid::from_str(line.trim()) {
                        if !parent_ids.contains(&oid) {
                            parent_ids.push(oid);
                        }
                    }
                }
            }
        }
        let mut parents = Vec::with_capacity(parent_ids.len());
        for pid in parent_ids {
            if let Ok(commit) = self.inner.find_commit(pid) {
                parents.push(commit);
            }
        }
        let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
        let oid = self
            .inner
            .commit(Some("HEAD"), &a, &c, message, &tree, &parent_refs)?;
        if state != git2::RepositoryState::Clean {
            let _ = self.inner.cleanup_state();
        }
        Ok(oid)
    }

    /// Walk commits touching `path` (most recent first, up to `max_count`).
    pub fn file_history(&self, path: &str, max_count: usize) -> Result<Vec<Commit>> {
        let mut walk = self.inner.revwalk()?;
        walk.set_sorting(git2::Sort::TOPOLOGICAL | git2::Sort::TIME)?;
        if walk.push_head().is_err() {
            return Ok(Vec::new());
        }
        let rel = Path::new(path);
        let mut matches = Vec::new();

        for oid_res in walk {
            let oid = oid_res?;
            let commit = self.inner.find_commit(oid)?;
            let tree = commit.tree()?;
            let cur_id = tree.get_path(rel).ok().map(|e| e.id());
            let touched = if commit.parent_count() > 0 {
                let p_tree = commit.parent(0)?.tree()?;
                let prev_id = p_tree.get_path(rel).ok().map(|e| e.id());
                cur_id != prev_id
            } else {
                cur_id.is_some()
            };
            if touched {
                matches.push(Commit::from_git2(&commit));
                if matches.len() >= max_count {
                    break;
                }
            }
        }
        Ok(matches)
    }

    /// Amend the current HEAD commit with the current index tree and message.
    pub fn amend_commit(&self, message: &str, author: &Signature, committer: &Signature) -> Result<Oid> {
        let head_commit = self.inner.head()?.peel_to_commit()?;
        let mut index = self.inner.index()?;
        let tree_id = index.write_tree()?;
        let tree = self.inner.find_tree(tree_id)?;
        let a = author.to_git2()?;
        let c = committer.to_git2()?;
        let oid = head_commit.amend(
            Some("HEAD"),
            Some(&a),
            Some(&c),
            None,
            Some(message),
            Some(&tree),
        )?;
        Ok(oid)
    }

    /// Walk all commits.
    pub fn commits(&self) -> Result<Vec<Commit>> { RevWalk::all(&self.inner) }

    /// Walk commits from HEAD.
    pub fn head_commits(&self) -> Result<Vec<Commit>> { RevWalk::from_head(&self.inner) }

    // Tags

    pub fn tags(&self) -> Result<Vec<Tag>> { Tag::list(&self.inner) }

    pub fn create_lightweight_tag(&self, name: &str, target: Oid) -> Result<()> {
        Tag::create_lightweight(&self.inner, name, target, false)
    }

    pub fn create_annotated_tag(&self, name: &str, target: Oid, message: &str) -> Result<()> {
        let sig = self.default_signature()?;
        Tag::create_annotated(&self.inner, name, target, message, &sig, false)
    }

    pub fn delete_tag(&self, name: &str) -> Result<()> {
        Tag::delete(&self.inner, name)
    }

    // Remotes

    pub fn remotes(&self) -> Result<Vec<RemoteInfo>> { Remote::list(&self.inner) }

    pub fn fetch(&self, remote: &str, prune: bool) -> Result<()> {
        self.fetch_with_auth(remote, prune, None)
    }

    pub fn fetch_with_auth(
        &self,
        remote: &str,
        prune: bool,
        auth: Option<(String, String)>,
    ) -> Result<()> {
        Remote::fetch_with_auth(&self.inner, remote, prune, None, auth)
    }

    pub fn push(&self, remote: &str, refspecs: &[&str]) -> Result<()> {
        self.push_with_auth(remote, refspecs, None)
    }

    pub fn push_with_auth(
        &self,
        remote: &str,
        refspecs: &[&str],
        auth: Option<(String, String)>,
    ) -> Result<()> {
        Remote::push_with_auth(&self.inner, remote, refspecs, None, auth)
    }

    /// Resolve the preferred remote for the current HEAD branch (upstream remote -> "origin" -> first remote).
    pub fn preferred_remote(&self) -> String {
        if let Ok(head) = self.inner.head() {
            if let Ok(refname) = head.name() {
                if let Ok(buf) = self.inner.branch_upstream_remote(refname) {
                    if let Ok(s) = buf.as_str() {
                        if !s.is_empty() {
                            return s.to_string();
                        }
                    }
                }
            }
        }
        if let Ok(remotes) = self.inner.remotes() {
            if remotes
                .iter()
                .filter_map(|r| r.ok())
                .any(|r| r == "origin")
            {
                return "origin".to_string();
            }
            if let Some(first) = remotes.iter().filter_map(|r| r.ok()).next() {
                return first.to_string();
            }
        }
        "origin".to_string()
    }

    /// Resolve the fetched target commit and branch short name for `remote`.
    fn resolve_pull_target(&self, remote: &str) -> Result<(String, git2::Commit<'_>)> {
        let head = self.inner.head()?;
        let branch_short = head.shorthand().unwrap_or("main").to_string();
        let target_commit = if let Ok(refname) = head.name() {
            if let Ok(up_buf) = self.inner.branch_upstream_name(refname) {
                if let Ok(up_ref) = up_buf.as_str() {
                    if let Ok(r) = self.inner.find_reference(up_ref) {
                        r.peel_to_commit()?
                    } else {
                        self.inner.find_reference("FETCH_HEAD")?.peel_to_commit()?
                    }
                } else {
                    self.inner.find_reference("FETCH_HEAD")?.peel_to_commit()?
                }
            } else {
                let guess = format!("refs/remotes/{}/{}", remote, branch_short);
                if let Ok(r) = self.inner.find_reference(&guess) {
                    r.peel_to_commit()?
                } else {
                    self.inner.find_reference("FETCH_HEAD")?.peel_to_commit()?
                }
            }
        } else {
            self.inner.find_reference("FETCH_HEAD")?.peel_to_commit()?
        };
        Ok((branch_short, target_commit))
    }

    /// Fetch from `remote` and merge/fast-forward the current branch from FETCH_HEAD (or upstream).
    pub fn pull_smart(&self, remote: &str) -> Result<MergeOutcome> {
        self.pull_smart_with_auth(remote, None)
    }

    /// Fetch from `remote` using optional credentials and merge/fast-forward HEAD.
    pub fn pull_smart_with_auth(
        &self,
        remote: &str,
        auth: Option<(String, String)>,
    ) -> Result<MergeOutcome> {
        self.fetch_with_auth(remote, false, auth)?;
        let (branch_short, target_commit) = self.resolve_pull_target(remote)?;
        self.merge_commit_into_head(
            &target_commit,
            &format!("{}/{}", remote, branch_short),
            false,
            false,
        )
    }

    /// Fetch from `remote` and rebase current branch commits onto upstream (`pull --rebase`).
    pub fn pull_rebase_with_auth(
        &self,
        remote: &str,
        auth: Option<(String, String)>,
    ) -> Result<MergeOutcome> {
        self.fetch_with_auth(remote, false, auth)?;
        let (_branch_short, target_commit) = self.resolve_pull_target(remote)?;
        let annotated = self.inner.find_annotated_commit(target_commit.id())?;
        let (analysis, _) = self.inner.merge_analysis(&[&annotated])?;

        if analysis.is_up_to_date() {
            return Ok(MergeOutcome::UpToDate);
        }
        if analysis.is_fast_forward() {
            let target_oid = target_commit.id();
            let head = self.inner.head()?;
            let refname = head
                .name()
                .map(str::to_string)
                .map_err(|_| GitError::Other("Invalid HEAD reference".into()))?;
            let mut reference = self.inner.find_reference(&refname)?;
            reference.set_target(target_oid, "pull --rebase fast-forward")?;
            self.inner.set_head(&refname)?;
            self.inner
                .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
            return Ok(MergeOutcome::FastForward(target_oid));
        }

        let sig = self.inner.signature()?;
        let mut rb = self.inner.rebase(None, Some(&annotated), None, None)?;
        let mut last_oid = target_commit.id();
        while let Some(step) = rb.next() {
            match step {
                Ok(_) => match rb.commit(None, &sig, None) {
                    Ok(oid) => last_oid = oid,
                    Err(e) => {
                        let conflicts = self.collect_conflicted_paths()?;
                        if !conflicts.is_empty() {
                            return Ok(MergeOutcome::Conflicts(conflicts));
                        }
                        let _ = rb.abort();
                        return Err(e.into());
                    }
                },
                Err(e) => {
                    let conflicts = self.collect_conflicted_paths()?;
                    if !conflicts.is_empty() {
                        return Ok(MergeOutcome::Conflicts(conflicts));
                    }
                    let _ = rb.abort();
                    return Err(e.into());
                }
            }
        }
        rb.finish(Some(&sig))?;
        let final_oid = self
            .inner
            .head()
            .ok()
            .and_then(|h| h.target())
            .unwrap_or(last_oid);
        Ok(MergeOutcome::Merged(final_oid))
    }

    fn collect_conflicted_paths(&self) -> Result<Vec<String>> {
        let index = self.inner.index()?;
        let mut files = Vec::new();
        if index.has_conflicts() {
            if let Ok(iter) = index.conflicts() {
                for conflict in iter.flatten() {
                    if let Some(entry) = conflict.our.or(conflict.their).or(conflict.ancestor) {
                        let p = String::from_utf8_lossy(&entry.path).into_owned();
                        if !files.contains(&p) {
                            files.push(p);
                        }
                    }
                }
            }
        }
        Ok(files)
    }

    /// Fetch from `remote` and fast-forward the current branch if possible.
    pub fn pull_fast_forward(&self, remote: &str) -> Result<String> {
        match self.pull_smart(remote)? {
            MergeOutcome::UpToDate => Ok("Already up to date".to_string()),
            MergeOutcome::FastForward(oid) => {
                let s = oid.to_string();
                Ok(format!("Fast-forwarded to {}", &s[..7.min(s.len())]))
            }
            MergeOutcome::Merged(oid) => {
                let s = oid.to_string();
                Ok(format!("Merged remote changes ({})", &s[..7.min(s.len())]))
            }
            MergeOutcome::Conflicts(files) => Err(GitError::Other(format!(
                "Pull produced conflicts in {} file(s): {}",
                files.len(),
                files.join(", ")
            ))),
        }
    }

    /// Push the current HEAD branch to `remote`, setting upstream tracking if unset.
    pub fn push_current_branch(&self, remote: &str) -> Result<String> {
        self.push_current_branch_with_auth(remote, None)
    }

    /// Push the current HEAD branch to `remote` using optional credentials.
    pub fn push_current_branch_with_auth(
        &self,
        remote: &str,
        auth: Option<(String, String)>,
    ) -> Result<String> {
        self.push_current_branch_ext_with_auth(remote, false, false, auth)
    }

    /// Extended push supporting `--force-with-lease` verification and pushing all tags.
    pub fn push_current_branch_ext_with_auth(
        &self,
        remote: &str,
        force_with_lease: bool,
        push_tags: bool,
        auth: Option<(String, String)>,
    ) -> Result<String> {
        if push_tags {
            let tags = self.tags()?;
            if tags.is_empty() {
                return Err(GitError::Other("No tags to push".into()));
            }
            let tag_specs: Vec<String> = tags
                .iter()
                .map(|t| format!("refs/tags/{}:refs/tags/{}", t.name, t.name))
                .collect();
            let refs: Vec<&str> = tag_specs.iter().map(String::as_str).collect();
            self.push_with_auth(remote, &refs, auth)?;
            return Ok(format!("Pushed {} tag(s) to {}", tags.len(), remote));
        }

        let head = self.inner.head()?;
        let refname = head
            .name()
            .ok()
            .filter(|n| n.starts_with("refs/heads/"))
            .ok_or_else(|| GitError::Other("Detached HEAD — cannot push".into()))?
            .to_string();
        let short = head.shorthand().unwrap_or(&refname).to_string();

        if force_with_lease {
            let expected = self
                .inner
                .find_reference(&format!("refs/remotes/{}/{}", remote, short))
                .ok()
                .and_then(|r| r.target());
            let live_remote_oid =
                Remote::advertised_ref_oid(&self.inner, remote, &refname, auth.clone())?;
            if let (Some(live), Some(exp)) = (live_remote_oid, expected) {
                if live != exp {
                    return Err(GitError::Other(format!(
                        "Force push aborted (--force-with-lease): {}/{} has moved remotely — fetch first",
                        remote, short
                    )));
                }
            } else if live_remote_oid.is_some() && expected.is_none() {
                return Err(GitError::Other(format!(
                    "Force push aborted (--force-with-lease): remote branch '{}/{}' exists without local tracking ref — fetch first",
                    remote, short
                )));
            }
        }

        let refspec = if force_with_lease {
            format!("+{}:{}", refname, refname)
        } else {
            format!("{}:{}", refname, refname)
        };
        self.push_with_auth(remote, &[&refspec], auth)?;

        // Set upstream tracking branch if none was configured yet
        if self.inner.branch_upstream_name(&refname).is_err() {
            if let Ok(mut branch) = self.inner.find_branch(&short, BranchType::Local) {
                let _ = branch.set_upstream(Some(&format!("{}/{}", remote, short)));
            }
        }
        Ok(if force_with_lease {
            format!("Force-pushed '{}' to {} (with lease)", short, remote)
        } else {
            format!("Pushed '{}' to {}", short, remote)
        })
    }

    // Status / Diff

    /// Get the working directory status split cleanly into staged and unstaged lists.
    pub fn working_tree_status(&self, include_untracked: bool) -> Result<WorkingTreeStatus> {
        let mut opts = StatusOptions::new();
        opts.include_untracked(include_untracked)
            .recurse_untracked_dirs(include_untracked)
            .include_ignored(false);
        let statuses = self.inner.statuses(Some(&mut opts))?;
        let mut out = WorkingTreeStatus::default();

        for entry in statuses.iter() {
            let path = entry.path().unwrap_or("").to_string();
            let s = entry.status();

            if s.intersects(git2::Status::CONFLICTED) {
                out.unstaged.push(FileStatus {
                    path,
                    status: FileStatusKind::Conflicted,
                });
                continue;
            }

            // Index (staged) status
            let staged_kind = if s.intersects(git2::Status::INDEX_NEW) {
                Some(FileStatusKind::New)
            } else if s.intersects(git2::Status::INDEX_MODIFIED) {
                Some(FileStatusKind::Modified)
            } else if s.intersects(git2::Status::INDEX_DELETED) {
                Some(FileStatusKind::Deleted)
            } else if s.intersects(git2::Status::INDEX_RENAMED) {
                Some(FileStatusKind::Renamed)
            } else if s.intersects(git2::Status::INDEX_TYPECHANGE) {
                Some(FileStatusKind::Typechange)
            } else {
                None
            };
            if let Some(kind) = staged_kind {
                out.staged.push(FileStatus {
                    path: path.clone(),
                    status: kind,
                });
            }

            // Worktree (unstaged) status
            let unstaged_kind = if s.intersects(git2::Status::WT_NEW) {
                Some(FileStatusKind::Untracked)
            } else if s.intersects(git2::Status::WT_MODIFIED) {
                Some(FileStatusKind::Modified)
            } else if s.intersects(git2::Status::WT_DELETED) {
                Some(FileStatusKind::Deleted)
            } else if s.intersects(git2::Status::WT_RENAMED) {
                Some(FileStatusKind::Renamed)
            } else if s.intersects(git2::Status::WT_TYPECHANGE) {
                Some(FileStatusKind::Typechange)
            } else {
                None
            };
            if let Some(kind) = unstaged_kind {
                out.unstaged.push(FileStatus {
                    path,
                    status: kind,
                });
            }
        }
        Ok(out)
    }

    /// Get the working directory status (legacy combined list).
    pub fn status(&self) -> Result<Vec<FileStatus>> {
        let wt = self.working_tree_status(true)?;
        let mut combined = wt.staged;
        combined.extend(wt.unstaged);
        Ok(combined)
    }

    /// Shared helper to convert two git trees into `Patch` diffs.
    fn diff_trees_to_patches(
        &self,
        base_tree: Option<&git2::Tree<'_>>,
        target_tree: &git2::Tree<'_>,
        context_lines: u32,
        ignore_whitespace: bool,
    ) -> Result<Vec<Patch>> {
        let mut opts = git2::DiffOptions::new();
        opts.context_lines(context_lines);
        if ignore_whitespace {
            opts.ignore_whitespace(true);
        }

        let diff =
            self.inner
                .diff_tree_to_tree(base_tree, Some(target_tree), Some(&mut opts))?;
        let mut patches = Vec::with_capacity(diff.deltas().len());
        for i in 0..diff.deltas().len() {
            if let Some(p) = Patch::from_diff(&diff, i) {
                patches.push(p);
            }
        }
        Ok(patches)
    }

    /// Compute all file patches for a commit against its first parent (or empty tree for root).
    pub fn commit_patches(
        &self,
        commit_id: Oid,
        context_lines: u32,
        ignore_whitespace: bool,
    ) -> Result<Vec<Patch>> {
        let commit = self.inner.find_commit(commit_id)?;
        let tree = commit.tree()?;
        let parent_tree = if commit.parent_count() > 0 {
            Some(commit.parent(0)?.tree()?)
        } else {
            None
        };
        self.diff_trees_to_patches(parent_tree.as_ref(), &tree, context_lines, ignore_whitespace)
    }

    /// Compute all file patches comparing `base_oid` -> `target_oid`.
    pub fn compare_commit_patches(
        &self,
        base_oid: Oid,
        target_oid: Oid,
        context_lines: u32,
        ignore_whitespace: bool,
    ) -> Result<Vec<Patch>> {
        let base_tree = self.inner.find_commit(base_oid)?.tree()?;
        let target_tree = self.inner.find_commit(target_oid)?.tree()?;
        self.diff_trees_to_patches(Some(&base_tree), &target_tree, context_lines, ignore_whitespace)
    }

    /// Read raw blob bytes for `path` at commit `commit_id` (capped at 16 MiB).
    pub fn blob_bytes_at(&self, commit_id: Oid, path: &str) -> Option<Vec<u8>> {
        const MAX_BLOB_BYTES: usize = 16 * 1024 * 1024;
        let commit = self.inner.find_commit(commit_id).ok()?;
        let tree = commit.tree().ok()?;
        let entry = tree.get_path(Path::new(path)).ok()?;
        let blob = entry.to_object(&self.inner).ok()?.into_blob().ok()?;
        let data = blob.content();
        (data.len() <= MAX_BLOB_BYTES).then(|| data.to_vec())
    }

    /// Read raw blob bytes for `path` in the current index (staged area), capped at 16 MiB.
    pub fn blob_bytes_in_index(&self, path: &str) -> Option<Vec<u8>> {
        const MAX_BLOB_BYTES: usize = 16 * 1024 * 1024;
        let index = self.inner.index().ok()?;
        let entry = index.get_path(Path::new(path), 0)?;
        let blob = self.inner.find_blob(entry.id).ok()?;
        let data = blob.content();
        (data.len() <= MAX_BLOB_BYTES).then(|| data.to_vec())
    }

    /// Read raw blob bytes for `path` at current HEAD commit, if any.
    pub fn blob_bytes_in_head(&self, path: &str) -> Option<Vec<u8>> {
        let head_oid = self.inner.head().ok()?.peel_to_commit().ok()?.id();
        self.blob_bytes_at(head_oid, path)
    }

    /// Compute a single `Patch` for a staged or unstaged working-tree file.
    pub fn working_tree_patch(
        &self,
        path: &str,
        staged: bool,
        is_untracked: bool,
        context_lines: u32,
        ignore_whitespace: bool,
    ) -> Result<Option<Patch>> {
        if !staged && is_untracked {
            let workdir = self.workdir().ok_or_else(|| GitError::Other("Bare repository".into()))?;
            let abs = workdir.join(path);
            let bytes = std::fs::read(&abs)?;
            return Ok(Some(Patch::from_untracked_bytes(path, &bytes)));
        }

        let mut opts = git2::DiffOptions::new();
        opts.context_lines(context_lines);
        let _ = opts.pathspec(path);
        if ignore_whitespace {
            opts.ignore_whitespace(true);
        }

        let diff = if staged {
            let head_tree = self
                .inner
                .head()
                .ok()
                .and_then(|h| h.peel_to_commit().ok())
                .and_then(|c| c.tree().ok());
            self.inner.diff_tree_to_index(head_tree.as_ref(), None, Some(&mut opts))?
        } else {
            self.inner.diff_index_to_workdir(None, Some(&mut opts))?
        };

        if diff.deltas().len() == 0 {
            return Ok(None);
        }
        Ok(Patch::from_diff(&diff, 0))
    }

    // Staging

    pub fn stage(&self, paths: &[&str]) -> Result<()> { Index::stage_files(&self.inner, paths) }
    pub fn unstage(&self, paths: &[&str]) -> Result<()> { Index::unstage_files(&self.inner, paths) }
    pub fn discard_files(&self, paths: &[&str], remove_untracked: bool) -> Result<()> {
        Index::discard_workdir_files(&self.inner, paths, remove_untracked)
    }
    pub fn stage_hunk(&self, path: &str, hunk: &Hunk) -> Result<()> {
        Index::apply_hunk(&self.inner, path, hunk, false, git2::ApplyLocation::Index)
    }
    pub fn unstage_hunk(&self, path: &str, hunk: &Hunk) -> Result<()> {
        Index::apply_hunk(&self.inner, path, hunk, true, git2::ApplyLocation::Index)
    }
    pub fn discard_hunk(&self, path: &str, hunk: &Hunk) -> Result<()> {
        Index::apply_hunk(&self.inner, path, hunk, true, git2::ApplyLocation::WorkDir)
    }
    pub fn stage_lines(
        &self,
        path: &str,
        hunk: &Hunk,
        selected_indices: &std::collections::BTreeSet<usize>,
    ) -> Result<()> {
        Index::apply_selected_lines(
            &self.inner,
            path,
            hunk,
            selected_indices,
            false,
            git2::ApplyLocation::Index,
        )
    }
    pub fn unstage_lines(
        &self,
        path: &str,
        hunk: &Hunk,
        selected_indices: &std::collections::BTreeSet<usize>,
    ) -> Result<()> {
        Index::apply_selected_lines(
            &self.inner,
            path,
            hunk,
            selected_indices,
            true,
            git2::ApplyLocation::Index,
        )
    }
    pub fn discard_lines(
        &self,
        path: &str,
        hunk: &Hunk,
        selected_indices: &std::collections::BTreeSet<usize>,
    ) -> Result<()> {
        Index::apply_selected_lines(
            &self.inner,
            path,
            hunk,
            selected_indices,
            true,
            git2::ApplyLocation::WorkDir,
        )
    }

    /// Append one or more ignore patterns to `<workdir>/.gitignore` without duplicates.
    pub fn add_to_gitignore(&self, patterns: &[&str]) -> Result<usize> {
        let wd = self
            .workdir()
            .ok_or_else(|| GitError::Other("Bare repositories have no .gitignore".into()))?;
        append_gitignore_patterns(wd, patterns).map_err(GitError::Other)
    }

    // Submodules

    pub fn submodules(&self) -> Result<Vec<SubmoduleInfo>> { Submodule::list(&self.inner) }

    // Stash

    pub fn stash_list(&mut self) -> Result<Vec<StashEntry>> { Stash::list(&mut self.inner) }
    pub fn stash_save(&mut self, msg: Option<&str>) -> Result<Oid> { Stash::save(&mut self.inner, msg) }
    pub fn stash_save_with_flags(&mut self, msg: Option<&str>, include_untracked: bool) -> Result<Oid> {
        Stash::save_with_flags(&mut self.inner, msg, include_untracked)
    }
    pub fn stash_apply(&mut self, index: usize) -> Result<()> { Stash::apply(&mut self.inner, index) }
    pub fn stash_drop(&mut self, index: usize) -> Result<()> { Stash::drop(&mut self.inner, index) }
    pub fn stash_pop(&mut self, index: usize) -> Result<()> { Stash::pop(&mut self.inner, index) }

    // Blame

    pub fn blame(&self, path: &str, from: Option<Oid>) -> Result<Blame> {
        Blame::file(&self.inner, path, from)
    }

    /// Compute line-by-line blame with file content at `commit_id`.
    pub fn blame_lines(&self, path: &str, commit_id: Oid) -> Result<Vec<BlameLine>> {
        let commit = self.inner.find_commit(commit_id)?;
        let tree = commit.tree()?;
        let entry = tree.get_path(Path::new(path))?;
        let blob = self.inner.find_blob(entry.id())?;
        if blob.is_binary() {
            return Ok(Vec::new());
        }
        let text = String::from_utf8_lossy(blob.content());
        let file_lines: Vec<&str> = text.lines().collect();
        let blame = self.blame(path, Some(commit_id))?;

        let mut out = Vec::with_capacity(file_lines.len());
        for hunk in &blame.hunks {
            let start = hunk.start_line.saturating_sub(1);
            let end = (start + hunk.line_count).min(file_lines.len());
            let hex = hunk.commit_id.to_string();
            let short_id = hex[..7.min(hex.len())].to_string();
            let date = hunk.signature.date_string();
            let ts = hunk.signature.time.timestamp();
            for i in start..end {
                out.push(BlameLine {
                    line_no: i + 1,
                    commit_id: hunk.commit_id,
                    short_id: short_id.clone(),
                    author: hunk.signature.name.clone(),
                    date: date.clone(),
                    timestamp: ts,
                    content: file_lines[i].to_string(),
                });
            }
        }
        Ok(out)
    }

    // Starred commits

    pub fn is_starred(&self, id: Oid) -> bool { self.starred_commits.contains(&id) }

    pub fn set_starred(&mut self, id: Oid, starred: bool) {
        if starred { self.starred_commits.insert(id); } else { self.starred_commits.remove(&id); }
        let _ = self.save_starred();
    }

    // Repository state

    /// Get the current repository state (normal, merge, rebase, etc.)
    pub fn state(&self) -> git2::RepositoryState { self.inner.state() }

    /// Clean up after merge/rebase/cherry-pick and restore HEAD working tree.
    pub fn abort_operation(&self) -> Result<()> {
        if matches!(
            self.state(),
            git2::RepositoryState::Rebase
                | git2::RepositoryState::RebaseInteractive
                | git2::RepositoryState::RebaseMerge
        ) {
            if let Ok(mut rb) = self.inner.open_rebase(None) {
                rb.abort()?;
                return Ok(());
            }
        }
        self.inner.cleanup_state()?;
        self.inner
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
        Ok(())
    }

    /// Resolve a conflicted path by taking `Ours` or `Theirs` and staging the result.
    pub fn resolve_conflict_side(&self, path: &str, side: ConflictSide) -> Result<()> {
        let mut opts = git2::build::CheckoutBuilder::new();
        opts.force();
        let _ = opts.path(path);
        match side {
            ConflictSide::Ours => {
                opts.use_ours(true);
            }
            ConflictSide::Theirs => {
                opts.use_theirs(true);
            }
        }
        self.inner.checkout_index(None, Some(&mut opts))?;
        self.stage(&[path])?;
        Ok(())
    }

    /// Read a working-tree file as UTF-8 (lossy) for conflict preview & resolution.
    pub fn read_workdir_file(&self, path: &str) -> Result<String> {
        let wd = self
            .workdir()
            .ok_or_else(|| GitError::Other("Repository has no working directory".into()))?;
        let bytes = std::fs::read(wd.join(path))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Resolve a single conflict chunk in `path`, returning remaining conflict count.
    pub fn apply_conflict_chunk(
        &self,
        path: &str,
        block_idx: usize,
        choice: crate::git::conflict::ConflictChunkChoice,
    ) -> Result<usize> {
        let wd = self
            .workdir()
            .ok_or_else(|| GitError::Other("Repository has no working directory".into()))?;
        let full = wd.join(path);
        let text = std::fs::read_to_string(&full)?;
        let (updated, remaining) =
            crate::git::conflict::resolve_conflict_block(&text, block_idx, choice)
                .map_err(GitError::Other)?;
        std::fs::write(&full, updated)?;
        Ok(remaining)
    }

    /// Revert a commit into the index and working tree.
    pub fn revert_commit(&self, id: Oid) -> Result<()> {
        let commit = self.inner.find_commit(id)?;
        self.inner.revert(&commit, None)?;
        Ok(())
    }

    /// Reset current HEAD (and optionally index/workdir) to a target commit.
    pub fn reset_to_commit(&self, id: Oid, kind: git2::ResetType) -> Result<()> {
        let obj = self.inner.find_object(id, Some(git2::ObjectType::Commit))?;
        self.inner.reset(&obj, kind, None)?;
        Ok(())
    }

    /// Clean up after merge/rebase/cherry-pick.
    pub fn cleanup_state(&self) -> Result<()> { self.inner.cleanup_state()?; Ok(()) }

    /// Cherry-pick a commit.
    pub fn cherry_pick(&self, id: Oid) -> Result<()> {
        let commit = self.inner.find_commit(id)?;
        self.inner.cherrypick(&commit, None)?;
        Ok(())
    }

    /// Merge a commit OID directly.
    pub fn merge(&self, id: Oid) -> Result<()> {
        let annotated = self.inner.find_annotated_commit(id)?;
        self.inner.merge(&[&annotated], None, None)?;
        Ok(())
    }

    /// Merge a named branch into HEAD, respecting `ff_only` and `no_ff` flags.
    pub fn merge_branch(&self, branch_name: &str, ff_only: bool, no_ff: bool) -> Result<MergeOutcome> {
        let branch = self.inner.find_branch(branch_name, BranchType::Local)?;
        let branch_ref = branch.into_reference();
        let target_commit = branch_ref.peel_to_commit()?;
        self.merge_commit_into_head(&target_commit, branch_name, ff_only, no_ff)
    }

    fn merge_commit_into_head(
        &self,
        target_commit: &git2::Commit<'_>,
        label: &str,
        ff_only: bool,
        no_ff: bool,
    ) -> Result<MergeOutcome> {
        let annotated = self.inner.find_annotated_commit(target_commit.id())?;
        let (analysis, _) = self.inner.merge_analysis(&[&annotated])?;

        if analysis.is_up_to_date() {
            return Ok(MergeOutcome::UpToDate);
        }

        if analysis.is_fast_forward() && !no_ff {
            let head = self.inner.head()?;
            let refname = head
                .name()
                .ok()
                .ok_or_else(|| GitError::Other("Cannot fast-forward detached HEAD".into()))?
                .to_string();
            self.inner.reference(
                &refname,
                target_commit.id(),
                true,
                &format!("merge {}: Fast-forward", label),
            )?;
            self.inner.set_head(&refname)?;
            self.inner
                .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))?;
            return Ok(MergeOutcome::FastForward(target_commit.id()));
        }

        if ff_only {
            return Err(GitError::Other(format!(
                "Cannot fast-forward '{}' into current branch",
                label
            )));
        }

        // Perform 3-way merge
        self.inner.merge(&[&annotated], None, None)?;
        let mut index = self.inner.index()?;
        if index.has_conflicts() {
            let mut conflicts = Vec::new();
            for c in index.conflicts()?.flatten() {
                if let Some(entry) = c.our.or(c.their).or(c.ancestor) {
                    conflicts.push(String::from_utf8_lossy(&entry.path).to_string());
                }
            }
            return Ok(MergeOutcome::Conflicts(conflicts));
        }

        let tree_id = index.write_tree()?;
        let tree = self.inner.find_tree(tree_id)?;
        let head_commit = self.inner.head()?.peel_to_commit()?;
        let sig = self.inner.signature()?;
        let msg = format!("Merge '{}'", label);
        let merge_oid = self.inner.commit(
            Some("HEAD"),
            &sig,
            &sig,
            &msg,
            &tree,
            &[&head_commit, target_commit],
        )?;
        self.inner.cleanup_state()?;
        Ok(MergeOutcome::Merged(merge_oid))
    }

    /// Access the inner git2 repository (for advanced operations).
    pub fn inner(&self) -> &git2::Repository { &self.inner }

    // Private helpers

    fn load_starred(repo: &git2::Repository) -> HashSet<Oid> {
        let star_path = repo.path().join("bm-git-client").join("starred");
        std::fs::read_to_string(star_path).map(|content| {
            content.lines().filter_map(|line| Oid::from_str(line.trim()).ok()).collect()
        }).unwrap_or_default()
    }

    fn save_starred(&self) -> Result<()> {
        let dir = self.app_dir();
        std::fs::create_dir_all(&dir)?;
        let content: String = self.starred_commits.iter().map(|id| id.to_string()).collect::<Vec<_>>().join("\n");
        std::fs::write(dir.join("starred"), content)?;
        Ok(())
    }
}

/// Append ignore rules to `<workdir>/.gitignore` while skipping exact duplicates.
pub fn append_gitignore_patterns(
    workdir: &Path,
    patterns: &[&str],
) -> std::result::Result<usize, String> {
    let gitignore_path = workdir.join(".gitignore");
    let existing = if gitignore_path.exists() {
        std::fs::read_to_string(&gitignore_path)
            .map_err(|e| format!("Failed to read .gitignore: {}", e))?
    } else {
        String::new()
    };

    let existing_lines: HashSet<&str> = existing.lines().map(str::trim).collect();
    let mut to_add: Vec<&str> = Vec::new();
    for &pat in patterns {
        let trimmed = pat.trim();
        if !trimmed.is_empty() && !existing_lines.contains(trimmed) && !to_add.contains(&trimmed) {
            to_add.push(trimmed);
        }
    }
    if to_add.is_empty() {
        return Ok(0);
    }

    let mut out = existing;
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for pat in &to_add {
        out.push_str(pat);
        out.push('\n');
    }
    std::fs::write(&gitignore_path, out)
        .map_err(|e| format!("Failed to write .gitignore: {}", e))?;
    Ok(to_add.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempRepoDir(PathBuf);
    impl TempRepoDir {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_client_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempRepoDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_sig() -> Signature {
        Signature::now("Test User", "test@example.com")
    }

    fn init_test_repo(dir: &Path) -> Repository {
        let repo = Repository::init(dir, false).unwrap();
        let mut cfg = repo.inner().config().unwrap();
        cfg.set_str("user.name", "Test User").unwrap();
        cfg.set_str("user.email", "test@example.com").unwrap();
        cfg.set_bool("core.autocrlf", false).unwrap();
        repo
    }

    #[test]
    fn stage_unstage_on_unborn_and_partial_staging() {
        let dir = TempRepoDir::new("stage_unstage");
        let repo = init_test_repo(&dir.0);
        assert!(repo.is_head_unborn());

        let file_path = dir.0.join("hello.txt");
        std::fs::write(&file_path, "line1\nline2\n").unwrap();

        let st = repo.working_tree_status(true).unwrap();
        assert_eq!(st.unstaged.len(), 1);
        assert_eq!(st.unstaged[0].status, FileStatusKind::Untracked);
        assert!(st.staged.is_empty());

        // Stage and unstage on unborn HEAD
        repo.stage(&["hello.txt"]).unwrap();
        let st = repo.working_tree_status(true).unwrap();
        assert_eq!(st.staged.len(), 1);
        assert!(st.unstaged.is_empty());

        repo.unstage(&["hello.txt"]).unwrap();
        let st = repo.working_tree_status(true).unwrap();
        assert!(st.staged.is_empty());
        assert_eq!(st.unstaged.len(), 1);

        // Commit initial file, then test partial staging (staged + unstaged simultaneously)
        repo.stage(&["hello.txt"]).unwrap();
        let sig = test_sig();
        let c1 = repo.commit("Initial commit", &sig, &sig).unwrap();
        assert!(!repo.is_head_unborn());

        std::fs::write(&file_path, "line1\nline2\nline3\n").unwrap();
        repo.stage(&["hello.txt"]).unwrap();
        std::fs::write(&file_path, "line1\nline2\nline3\nline4\n").unwrap();

        let st = repo.working_tree_status(true).unwrap();
        assert_eq!(st.staged.len(), 1);
        assert_eq!(st.unstaged.len(), 1);
        assert_eq!(st.staged[0].path, "hello.txt");
        assert_eq!(st.unstaged[0].path, "hello.txt");

        // Amend commit
        repo.stage(&["hello.txt"]).unwrap();
        let c1_amended = repo.amend_commit("Amended initial", &sig, &sig).unwrap();
        assert_ne!(c1, c1_amended);
        let commits = repo.head_commits().unwrap();
        assert_eq!(commits.len(), 1);
        assert_eq!(commits[0].summary(), "Amended initial");
    }

    #[test]
    fn stage_deleted_file_and_discard_modified() {
        let dir = TempRepoDir::new("delete_discard");
        let repo = init_test_repo(&dir.0);
        let sig = test_sig();
        let f = dir.0.join("notes.txt");
        std::fs::write(&f, "alpha\nbeta\n").unwrap();
        repo.stage(&["notes.txt"]).unwrap();
        repo.commit("Add notes", &sig, &sig).unwrap();

        // Modify and discard
        std::fs::write(&f, "corrupted\n").unwrap();
        repo.discard_files(&["notes.txt"], false).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "alpha\nbeta\n");

        // Delete and stage deletion
        std::fs::remove_file(&f).unwrap();
        repo.stage(&["notes.txt"]).unwrap();
        let st = repo.working_tree_status(true).unwrap();
        assert_eq!(st.staged.len(), 1);
        assert_eq!(st.staged[0].status, FileStatusKind::Deleted);
    }

    #[test]
    fn branch_checkout_rename_delete_and_merge_outcomes() {
        let dir = TempRepoDir::new("branches_merge");
        let repo = init_test_repo(&dir.0);
        let sig = test_sig();

        std::fs::write(dir.0.join("a.txt"), "base\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        let base = repo.commit("Base", &sig, &sig).unwrap();

        repo.create_branch("feature", base, false).unwrap();
        repo.checkout_branch("feature").unwrap();
        assert_eq!(repo.head().unwrap().short_name, "feature");

        std::fs::write(dir.0.join("b.txt"), "feat\n").unwrap();
        repo.stage(&["b.txt"]).unwrap();
        repo.commit("Feature work", &sig, &sig).unwrap();

        // Switch back to initial branch and create conflicting/divergent commit
        let branches = repo.branches(Some(BranchType::Local)).unwrap();
        let main_name = branches
            .iter()
            .find(|b| b.name != "feature")
            .unwrap()
            .name
            .clone();
        repo.checkout_branch(&main_name).unwrap();

        std::fs::write(dir.0.join("c.txt"), "main\n").unwrap();
        repo.stage(&["c.txt"]).unwrap();
        repo.commit("Main work", &sig, &sig).unwrap();

        // ff_only should error because branches diverged
        assert!(repo.merge_branch("feature", true, false).is_err());

        // Normal 3-way merge should succeed cleanly
        match repo.merge_branch("feature", false, false).unwrap() {
            MergeOutcome::Merged(_) => {}
            other => panic!("Expected Merged outcome, got {:?}", other),
        }
        assert!(dir.0.join("b.txt").exists());
        assert!(dir.0.join("c.txt").exists());

        repo.rename_branch("feature", "feature-renamed").unwrap();
        assert!(repo
            .branches(Some(BranchType::Local))
            .unwrap()
            .iter()
            .any(|b| b.name == "feature-renamed"));
        repo.delete_branch("feature-renamed").unwrap();
        assert!(!repo
            .branches(Some(BranchType::Local))
            .unwrap()
            .iter()
            .any(|b| b.name == "feature-renamed"));
    }

    #[test]
    fn untracked_and_hunk_staging() {
        let dir = TempRepoDir::new("hunk_staging");
        let repo = init_test_repo(&dir.0);
        let sig = test_sig();

        // Untracked patch synthesis
        let f = dir.0.join("code.rs");
        std::fs::write(&f, "fn a() {}\n").unwrap();
        let untracked_patch = repo
            .working_tree_patch("code.rs", false, true, 3, false)
            .unwrap()
            .unwrap();
        assert_eq!(untracked_patch.stats.additions, 1);
        assert_eq!(untracked_patch.hunks.len(), 1);

        // Commit multi-line file with far-apart edits to get 2 separate hunks
        let initial: Vec<String> = (1..=20).map(|i| format!("line {}", i)).collect();
        std::fs::write(&f, format!("{}\n", initial.join("\n"))).unwrap();
        repo.stage(&["code.rs"]).unwrap();
        repo.commit("Init 20 lines", &sig, &sig).unwrap();

        let mut modified = initial.clone();
        modified[0] = "line 1 modified".to_string();
        modified[19] = "line 20 modified".to_string();
        std::fs::write(&f, format!("{}\n", modified.join("\n"))).unwrap();

        let patch = repo
            .working_tree_patch("code.rs", false, false, 1, false)
            .unwrap()
            .unwrap();
        assert_eq!(patch.hunks.len(), 2);

        // Stage only the first hunk
        repo.stage_hunk("code.rs", &patch.hunks[0]).unwrap();
        let st = repo.working_tree_status(true).unwrap();
        assert_eq!(st.staged.len(), 1);
        assert_eq!(st.unstaged.len(), 1);

        // Unstage that hunk again
        let staged_patch = repo
            .working_tree_patch("code.rs", true, false, 1, false)
            .unwrap()
            .unwrap();
        repo.unstage_hunk("code.rs", &staged_patch.hunks[0]).unwrap();
        let st_after = repo.working_tree_status(true).unwrap();
        assert!(st_after.staged.is_empty());
        assert_eq!(st_after.unstaged.len(), 1);
    }

    #[test]
    fn conflict_resolution_ours_theirs_and_abort() {
        let dir = TempRepoDir::new("conflicts");
        let repo = init_test_repo(&dir.0);
        let sig = test_sig();

        let f = dir.0.join("shared.txt");
        std::fs::write(&f, "base line\n").unwrap();
        repo.stage(&["shared.txt"]).unwrap();
        let base = repo.commit("Base", &sig, &sig).unwrap();

        repo.create_branch("side", base, false).unwrap();
        repo.checkout_branch("side").unwrap();
        std::fs::write(&f, "theirs line\n").unwrap();
        repo.stage(&["shared.txt"]).unwrap();
        repo.commit("Side change", &sig, &sig).unwrap();

        let main_name = repo
            .branches(Some(BranchType::Local))
            .unwrap()
            .into_iter()
            .find(|b| b.name != "side")
            .unwrap()
            .name;
        repo.checkout_branch(&main_name).unwrap();
        std::fs::write(&f, "ours line\n").unwrap();
        repo.stage(&["shared.txt"]).unwrap();
        repo.commit("Main change", &sig, &sig).unwrap();

        // Trigger conflict and abort
        match repo.merge_branch("side", false, false).unwrap() {
            MergeOutcome::Conflicts(paths) => assert_eq!(paths, vec!["shared.txt"]),
            other => panic!("Expected Conflicts, got {:?}", other),
        }
        assert_eq!(repo.state(), git2::RepositoryState::Merge);
        repo.abort_operation().unwrap();
        assert_eq!(repo.state(), git2::RepositoryState::Clean);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "ours line\n");

        // Trigger conflict again and resolve with Theirs
        assert!(matches!(
            repo.merge_branch("side", false, false).unwrap(),
            MergeOutcome::Conflicts(_)
        ));
        repo.resolve_conflict_side("shared.txt", ConflictSide::Theirs)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "theirs line\n");
        let st = repo.working_tree_status(true).unwrap();
        assert!(!st
            .unstaged
            .iter()
            .any(|s| s.status == FileStatusKind::Conflicted));
    }

    #[test]
    fn revert_reset_and_blame_lines() {
        let dir = TempRepoDir::new("revert_reset_blame");
        let repo = init_test_repo(&dir.0);
        let sig = test_sig();
        let f = dir.0.join("app.txt");

        std::fs::write(&f, "alpha\nbeta\n").unwrap();
        repo.stage(&["app.txt"]).unwrap();
        let c1 = repo.commit("First", &sig, &sig).unwrap();

        std::fs::write(&f, "alpha\nbeta\ngamma\n").unwrap();
        repo.stage(&["app.txt"]).unwrap();
        let c2 = repo.commit("Second", &sig, &sig).unwrap();

        let blame = repo.blame_lines("app.txt", c2).unwrap();
        assert_eq!(blame.len(), 3);
        assert_eq!(blame[0].commit_id, c1);
        assert_eq!(blame[2].commit_id, c2);

        // Revert c2
        repo.revert_commit(c2).unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "alpha\nbeta\n");
        repo.abort_operation().unwrap();

        // Soft reset back to c1 keeps c2's change staged
        repo.reset_to_commit(c1, git2::ResetType::Soft).unwrap();
        assert_eq!(repo.head().unwrap().target, c1);
        let st_soft = repo.working_tree_status(true).unwrap();
        assert_eq!(st_soft.staged.len(), 1);

        // Hard reset back to c1 cleans index & workdir
        repo.reset_to_commit(c1, git2::ResetType::Hard).unwrap();
        assert!(repo.working_tree_status(true).unwrap().is_clean());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "alpha\nbeta\n");
    }

    #[test]
    fn preferred_remote_and_local_bare_pull_push() {
        let bare_dir = TempRepoDir::new("bare_remote");
        let _bare = Repository::init(&bare_dir.0, true).unwrap();
        let url = bare_dir.0.to_str().unwrap();

        let dir_a = TempRepoDir::new("work_a");
        let repo_a = init_test_repo(&dir_a.0);
        let sig = test_sig();
        std::fs::write(dir_a.0.join("readme.md"), "hello\n").unwrap();
        repo_a.stage(&["readme.md"]).unwrap();
        repo_a.commit("Init", &sig, &sig).unwrap();

        Remote::add(repo_a.inner(), "upstream", url).unwrap();
        assert_eq!(repo_a.preferred_remote(), "upstream");
        repo_a.push_current_branch("upstream").unwrap();
        assert_eq!(repo_a.preferred_remote(), "upstream");

        // Clone into B, make a commit in B and push, then pull from A
        let dir_b = TempRepoDir::new("work_b");
        let _ = std::fs::remove_dir_all(&dir_b.0);
        let repo_b = Repository::clone(url, &dir_b.0, false).unwrap();
        {
            let mut cfg = repo_b.inner().config().unwrap();
            cfg.set_str("user.name", "User B").unwrap();
            cfg.set_str("user.email", "b@example.com").unwrap();
            cfg.set_bool("core.autocrlf", false).unwrap();
        }
        std::fs::write(dir_b.0.join("b.md"), "from b\n").unwrap();
        repo_b.stage(&["b.md"]).unwrap();
        repo_b.commit("Commit B", &sig, &sig).unwrap();
        repo_b.push_current_branch("origin").unwrap();

        // Diverge A and pull smart (3-way merge)
        std::fs::write(dir_a.0.join("a.md"), "from a\n").unwrap();
        repo_a.stage(&["a.md"]).unwrap();
        repo_a.commit("Commit A", &sig, &sig).unwrap();

        match repo_a.pull_smart("upstream").unwrap() {
            MergeOutcome::Merged(_) => {}
            other => panic!("Expected Merged on diverged pull, got {:?}", other),
        }
        assert!(dir_a.0.join("b.md").exists());
    }

    #[test]
    fn checkout_remote_branch_creates_tracking_and_stash_commit_is_inspectable() {
        let bare_dir = TempRepoDir::new("remote_track_bare");
        let _bare = Repository::init(&bare_dir.0, true).unwrap();
        let url = bare_dir.0.to_str().unwrap();

        let dir_a = TempRepoDir::new("remote_track_a");
        let mut repo_a = init_test_repo(&dir_a.0);
        let sig = test_sig();
        std::fs::write(dir_a.0.join("base.txt"), "one\n").unwrap();
        repo_a.stage(&["base.txt"]).unwrap();
        repo_a.commit("Base", &sig, &sig).unwrap();

        repo_a.create_branch("feature", repo_a.head().unwrap().target, false).unwrap();
        repo_a.checkout_branch("feature").unwrap();
        std::fs::write(dir_a.0.join("feat.txt"), "feat\n").unwrap();
        repo_a.stage(&["feat.txt"]).unwrap();
        let feat_oid = repo_a.commit("Feature", &sig, &sig).unwrap();

        Remote::add(repo_a.inner(), "origin", url).unwrap();
        repo_a.push("origin", &["refs/heads/master:refs/heads/master", "refs/heads/feature:refs/heads/feature"]).unwrap();

        // Clone repo_b (starts on master) and check out remote tracking branch origin/feature
        let dir_b = TempRepoDir::new("remote_track_b");
        let _ = std::fs::remove_dir_all(&dir_b.0);
        let mut repo_b = Repository::clone(url, &dir_b.0, false).unwrap();
        {
            let mut cfg = repo_b.inner().config().unwrap();
            cfg.set_str("user.name", "Test User").unwrap();
            cfg.set_str("user.email", "test@example.com").unwrap();
            cfg.set_bool("core.autocrlf", false).unwrap();
        }
        assert!(repo_b.checkout_remote_branch("origin/HEAD").is_err());

        let local = repo_b.checkout_remote_branch("origin/feature").unwrap();
        assert_eq!(local, "feature");
        assert_eq!(repo_b.head().unwrap().short_name, "feature");
        assert_eq!(repo_b.head().unwrap().target, feat_oid);
        let branches = repo_b.branches(Some(git2::BranchType::Local)).unwrap();
        let feat_branch = branches.iter().find(|b| b.name == "feature").unwrap();
        assert_eq!(feat_branch.upstream.as_deref(), Some("origin/feature"));

        // Make a dirty change, stash it, and inspect the stash commit's patches
        std::fs::write(dir_b.0.join("base.txt"), "stashed edit\n").unwrap();
        repo_b.stash_save(Some("wip edit")).unwrap();
        let stashes = repo_b.stash_list().unwrap();
        assert_eq!(stashes.len(), 1);
        let stash_commit = repo_b.find_commit(stashes[0].id).unwrap();
        assert!(stash_commit.summary().contains("wip edit"));
        let patches = repo_b.commit_patches(stashes[0].id, 3, false).unwrap();
        assert!(patches.iter().any(|p| p.path == "base.txt"));
        // Silence unused mut warning cleanly
        let _ = &mut repo_a;
    }

    #[test]
    fn pull_rebase_force_with_lease_compare_and_file_history() {
        let bare_dir = TempRepoDir::new("adv_ops_bare");
        let _bare = Repository::init(&bare_dir.0, true).unwrap();
        let url = bare_dir.0.to_str().unwrap();
        let sig = test_sig();

        let dir_a = TempRepoDir::new("adv_ops_a");
        let mut repo_a = init_test_repo(&dir_a.0);
        std::fs::write(dir_a.0.join("a.txt"), "v1\n").unwrap();
        std::fs::write(dir_a.0.join("b.txt"), "one\n").unwrap();
        repo_a.stage(&["a.txt", "b.txt"]).unwrap();
        let init_oid = repo_a.commit("Initial", &sig, &sig).unwrap();
        Remote::add(repo_a.inner(), "origin", url).unwrap();
        repo_a.push_current_branch("origin").unwrap();

        // Clone into B and push a commit touching b.txt
        let dir_b = TempRepoDir::new("adv_ops_b");
        let _ = std::fs::remove_dir_all(&dir_b.0);
        let repo_b = Repository::clone(url, &dir_b.0, false).unwrap();
        {
            let mut cfg = repo_b.inner().config().unwrap();
            cfg.set_str("user.name", "User B").unwrap();
            cfg.set_str("user.email", "b@example.com").unwrap();
            cfg.set_bool("core.autocrlf", false).unwrap();
        }
        std::fs::write(dir_b.0.join("b.txt"), "two\n").unwrap();
        repo_b.stage(&["b.txt"]).unwrap();
        repo_b.commit("B modifies b", &sig, &sig).unwrap();
        repo_b.push_current_branch("origin").unwrap();

        // Repo A makes a diverging local commit on a.txt BEFORE fetching B's commit ->
        // force-with-lease should fail cleanly because origin/master moved!
        std::fs::write(dir_a.0.join("a.txt"), "v2\n").unwrap();
        repo_a.stage(&["a.txt"]).unwrap();
        let a2_oid = repo_a.commit("A modifies a", &sig, &sig).unwrap();
        let lease_err = repo_a
            .push_current_branch_ext_with_auth("origin", true, false, None)
            .unwrap_err()
            .to_string();
        assert!(lease_err.contains("force-with-lease"));

        // Pull --rebase in A rebases A's commit cleanly on top of B's commit!
        match repo_a.pull_rebase_with_auth("origin", None).unwrap() {
            MergeOutcome::Merged(new_head) => {
                assert_ne!(new_head, a2_oid);
            }
            other => panic!("Expected Merged rebase outcome, got {:?}", other),
        }
        assert_eq!(std::fs::read_to_string(dir_a.0.join("b.txt")).unwrap(), "two\n");
        assert_eq!(std::fs::read_to_string(dir_a.0.join("a.txt")).unwrap(), "v2\n");

        // Now A can force-push with lease (origin/master matches fetched remote head)!
        let msg = repo_a
            .push_current_branch_ext_with_auth("origin", true, false, None)
            .unwrap();
        assert!(msg.contains("Force-pushed"));

        // Verify file history returns only commits touching a.txt (2 commits: Initial + A modifies a).
        let a_hist = repo_a.file_history("a.txt", 20).unwrap();
        assert_eq!(a_hist.len(), 2);
        assert_eq!(a_hist[0].summary(), "A modifies a");
        assert_eq!(a_hist[1].id(), init_oid);

        // Verify compare_commit_patches between Initial and current HEAD shows both a.txt and b.txt!
        let head_oid = repo_a.head().unwrap().target;
        let cmp = repo_a.compare_commit_patches(init_oid, head_oid, 3, false).unwrap();
        assert_eq!(cmp.len(), 2);
        let _ = &mut repo_a;
    }

    #[test]
    fn append_gitignore_deduplicates_and_hides_untracked_files() {
        let dir = TempRepoDir::new("gitignore_helper");
        let repo = init_test_repo(&dir.0);
        std::fs::write(dir.0.join("secret.log"), "debug\n").unwrap();
        std::fs::write(dir.0.join("keep.txt"), "ok\n").unwrap();

        let added = repo.add_to_gitignore(&["*.log", "*.log"]).unwrap();
        assert_eq!(added, 1);
        assert_eq!(repo.add_to_gitignore(&["*.log"]).unwrap(), 0);

        let wt = repo.working_tree_status(true).unwrap();
        assert!(wt.unstaged.iter().any(|f| f.path == ".gitignore"));
        assert!(wt.unstaged.iter().any(|f| f.path == "keep.txt"));
        assert!(!wt.unstaged.iter().any(|f| f.path == "secret.log"));
    }

    #[test]
    fn partial_line_stage_unstage_and_discard() {
        let dir = TempRepoDir::new("partial_lines");
        let repo = init_test_repo(&dir.0);
        let sig = Signature::now("Tester", "t@example.com");
        std::fs::write(dir.0.join("f.txt"), "l1\nl2\nl3\n").unwrap();
        repo.stage(&["f.txt"]).unwrap();
        repo.commit("Init", &sig, &sig).unwrap();

        // Modify multiple lines in one hunk: delete l2, add a & b after l3
        std::fs::write(dir.0.join("f.txt"), "l1\nl3\na\nb\n").unwrap();
        let patch = repo
            .working_tree_patch("f.txt", false, false, 3, false)
            .unwrap()
            .expect("unstaged patch");
        let hunk = &patch.hunks[0];
        let a_idx = hunk
            .lines
            .iter()
            .position(|l| l.origin == crate::git::patch::LineOrigin::Addition && l.content == "a\n")
            .unwrap();

        // Stage ONLY line "a\n"
        let mut sel = std::collections::BTreeSet::new();
        sel.insert(a_idx);
        repo.stage_lines("f.txt", hunk, &sel).unwrap();

        // Index has l1, l2, l3, a (not l2 deletion, not b); unstaged now shows l2 deletion + b addition
        let staged_patch = repo
            .working_tree_patch("f.txt", true, false, 3, false)
            .unwrap()
            .expect("staged patch");
        assert_eq!(staged_patch.stats.additions, 1);
        assert_eq!(staged_patch.stats.deletions, 0);

        // Unstage ONLY line "a\n"
        let staged_hunk = &staged_patch.hunks[0];
        let staged_a_idx = staged_hunk
            .lines
            .iter()
            .position(|l| l.origin == crate::git::patch::LineOrigin::Addition && l.content == "a\n")
            .unwrap();
        let mut usel = std::collections::BTreeSet::new();
        usel.insert(staged_a_idx);
        repo.unstage_lines("f.txt", staged_hunk, &usel).unwrap();
        assert!(repo
            .working_tree_patch("f.txt", true, false, 3, false)
            .unwrap()
            .is_none());

        // Discard ONLY line "b\n" from working tree
        let patch2 = repo
            .working_tree_patch("f.txt", false, false, 3, false)
            .unwrap()
            .expect("unstaged patch2");
        let hunk2 = &patch2.hunks[0];
        let b_idx = hunk2
            .lines
            .iter()
            .position(|l| l.origin == crate::git::patch::LineOrigin::Addition && l.content == "b\n")
            .unwrap();
        let mut dsel = std::collections::BTreeSet::new();
        dsel.insert(b_idx);
        repo.discard_lines("f.txt", hunk2, &dsel).unwrap();
        assert_eq!(std::fs::read_to_string(dir.0.join("f.txt")).unwrap(), "l1\nl3\na\n");
    }

    #[test]
    fn checkout_pr_ref_fetches_and_updates_local_branch() {
        let bare_dir = TempRepoDir::new("pr_bare");
        let work_dir = TempRepoDir::new("pr_work");
        let bare = Repository::init(&bare_dir.0, true).unwrap();
        let sig = Signature::now("Tester", "t@example.com");

        // Populate bare repo with main commit + refs/pull/7/head commit via work_dir
        let repo = init_test_repo(&work_dir.0);
        std::fs::write(work_dir.0.join("a.txt"), "base\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        let base_oid = repo.commit("Base", &sig, &sig).unwrap();
        repo.rename_branch(&repo.head().unwrap().short_name, "main").unwrap();
        Remote::add(repo.inner(), "origin", &bare_dir.0.to_string_lossy()).unwrap();
        repo.push("origin", &["refs/heads/main:refs/heads/main"]).unwrap();

        // Create a PR branch commit and push it to refs/pull/7/head on bare remote
        repo.create_branch("tmp-pr", base_oid, false).unwrap();
        repo.checkout_branch("tmp-pr").unwrap();
        std::fs::write(work_dir.0.join("a.txt"), "pr v1\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        let pr1_oid = repo.commit("PR v1", &sig, &sig).unwrap();
        repo.push("origin", &["refs/heads/tmp-pr:refs/pull/7/head"]).unwrap();

        // Switch back to main and delete tmp-pr, then checkout PR #7 via checkout_pr_ref_with_auth
        repo.checkout_branch("main").unwrap();
        repo.delete_branch("tmp-pr").unwrap();
        let checked = repo
            .checkout_pr_ref_with_auth("origin", "refs/pull/7/head", "pr/7-feature", None)
            .unwrap();
        assert_eq!(checked, "pr/7-feature");
        assert_eq!(repo.head().unwrap().short_name, "pr/7-feature");
        assert_eq!(repo.head().unwrap().target, pr1_oid);
        assert_eq!(std::fs::read_to_string(work_dir.0.join("a.txt")).unwrap(), "pr v1\n");

        // Advance refs/pull/7/head from another branch/push and verify updating while checked out
        std::fs::write(work_dir.0.join("a.txt"), "pr v2\n").unwrap();
        repo.stage(&["a.txt"]).unwrap();
        let pr2_oid = repo.commit("PR v2", &sig, &sig).unwrap();
        repo.push("origin", &["refs/heads/pr/7-feature:refs/pull/7/head"]).unwrap();
        assert_eq!(
            bare.inner().find_reference("refs/pull/7/head").unwrap().target(),
            Some(pr2_oid)
        );
        repo.reset_to_commit(pr1_oid, git2::ResetType::Hard).unwrap();
        repo.checkout_pr_ref_with_auth("origin", "refs/pull/7/head", "pr/7-feature", None)
            .unwrap();
        assert_eq!(repo.head().unwrap().target, pr2_oid);
        assert_eq!(std::fs::read_to_string(work_dir.0.join("a.txt")).unwrap(), "pr v2\n");
    }
}
