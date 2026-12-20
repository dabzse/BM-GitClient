// BM::GitClient — Remote wrapper
// Ported from src/git/Remote.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;
use crate::cred::helper::CredentialHelper;
use crate::cred::store::CredentialStore;
use git2::{Cred, CredentialType, FetchOptions, PushOptions, RemoteCallbacks};
use std::cell::Cell;

/// Plaintext username/password or token credentials passed for remote ops.
pub type AuthCredentials = (String, String);

/// Information about a git remote.
#[derive(Debug, Clone)]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
    pub push_url: Option<String>,
}

/// Progress state during fetch/push.
#[derive(Debug, Clone, Copy)]
pub enum TransferState { Fetching, Resolving, Pushing }

/// Progress callback signature.
pub type ProgressCallback = Box<dyn Fn(TransferState, usize, usize) -> bool + Send>;

/// Remote operations wrapper.
pub struct Remote;

impl Remote {
    /// Build `RemoteCallbacks` with SSH-agent / key discovery, `CredentialStore`, and helper auth.
    fn callbacks<'a>(progress: Option<ProgressCallback>) -> RemoteCallbacks<'a> {
        Self::callbacks_with_auth(progress, None)
    }

    fn callbacks_with_auth<'a>(
        progress: Option<ProgressCallback>,
        override_auth: Option<AuthCredentials>,
    ) -> RemoteCallbacks<'a> {
        let mut cbs = RemoteCallbacks::new();
        let attempts = Cell::new(0u32);
        let ssh_keys = crate::ssh::discover_keys();

        cbs.credentials(move |url, username_from_url, allowed_types| {
            let attempt = attempts.get();
            attempts.set(attempt + 1);
            if attempt > 4 {
                return Err(git2::Error::from_str("Authentication failed after multiple attempts"));
            }

            let user = username_from_url.unwrap_or("git");

            if allowed_types.contains(CredentialType::SSH_KEY) {
                if attempt == 0 {
                    if let Ok(cred) = Cred::ssh_key_from_agent(user) {
                        return Ok(cred);
                    }
                }
                let key_idx = attempt.saturating_sub(1) as usize;
                if let Some(key) = ssh_keys.get(key_idx) {
                    let pub_path = key.public_key_path.exists().then_some(key.public_key_path.as_path());
                    if let Ok(cred) = Cred::ssh_key(user, pub_path, &key.private_key_path, None) {
                        return Ok(cred);
                    }
                }
            }

            if allowed_types.contains(CredentialType::USER_PASS_PLAINTEXT) {
                if let Some((ref u, ref p)) = override_auth {
                    if attempt == 0 {
                        return Cred::userpass_plaintext(u, p);
                    }
                    return Err(git2::Error::from_str("Authentication rejected provided credentials"));
                }
                if attempt == 0 {
                    let helper = CredentialHelper::from_config();
                    if let Some((u, p)) = helper.get(url, username_from_url) {
                        return Cred::userpass_plaintext(&u, &p);
                    }
                    if let Some((u, p)) =
                        crate::host::AccountManager::resolve_git_credentials_from_disk(url)
                    {
                        return Cred::userpass_plaintext(&u, &p);
                    }
                    let store = CredentialStore::default();
                    if let Some(username) = username_from_url {
                        if let Some(p) = store.get_for_user(url, username) {
                            return Cred::userpass_plaintext(username, &p);
                        }
                    } else if let Some((u, p)) = store.get(url) {
                        return Cred::userpass_plaintext(&u, &p);
                    }
                    if let Ok(cfg) = git2::Config::open_default() {
                        if let Ok(cred) = Cred::credential_helper(&cfg, url, username_from_url) {
                            return Ok(cred);
                        }
                    }
                }
            }

            if allowed_types.contains(CredentialType::USERNAME) {
                return Cred::username(user);
            }

            if allowed_types.contains(CredentialType::DEFAULT) {
                return Cred::default();
            }

            Err(git2::Error::from_str("No matching credentials available"))
        });

        if let Some(progress) = progress {
            cbs.transfer_progress(move |stats| {
                progress(TransferState::Fetching, stats.received_objects(), stats.total_objects())
            });
        }
        cbs
    }

    /// List all remotes.
    pub fn list(repo: &git2::Repository) -> Result<Vec<RemoteInfo>> {
        let names = repo.remotes()?;
        let mut remotes = Vec::new();
        for name in names.iter().filter_map(|r| r.ok()) {
            if let Ok(remote) = repo.find_remote(name) {
                remotes.push(RemoteInfo {
                    name: name.to_string(),
                    url: remote.url().unwrap_or("").to_string(),
                    push_url: remote.pushurl().ok().flatten().map(|s| s.to_string()),
                });
            }
        }
        Ok(remotes)
    }

    /// Query the current OID of `refname` advertised by `remote_name` (used for `--force-with-lease`).
    pub fn advertised_ref_oid(
        repo: &git2::Repository,
        remote_name: &str,
        refname: &str,
        auth: Option<AuthCredentials>,
    ) -> Result<Option<git2::Oid>> {
        let mut remote = repo.find_remote(remote_name)?;
        let cbs = Self::callbacks_with_auth(None, auth);
        remote.connect_auth(git2::Direction::Fetch, Some(cbs), None)?;
        let oid = remote
            .list()?
            .iter()
            .find(|head| head.name() == refname)
            .map(|head| head.oid());
        let _ = remote.disconnect();
        Ok(oid)
    }

    /// Fetch from a remote.
    pub fn fetch(repo: &git2::Repository, remote_name: &str, prune: bool,
                 progress: Option<ProgressCallback>) -> Result<()> {
        Self::fetch_with_auth(repo, remote_name, prune, progress, None)
    }

    /// Fetch from a remote using optional explicit credentials.
    pub fn fetch_with_auth(
        repo: &git2::Repository,
        remote_name: &str,
        prune: bool,
        progress: Option<ProgressCallback>,
        auth: Option<AuthCredentials>,
    ) -> Result<()> {
        let mut remote = repo.find_remote(remote_name)?;
        let cbs = Self::callbacks_with_auth(progress, auth);
        let mut opts = FetchOptions::new();
        opts.remote_callbacks(cbs);
        if prune { opts.prune(git2::FetchPrune::On); }
        remote.fetch(&[] as &[&str], Some(&mut opts), None)?;
        Ok(())
    }

    /// Fetch specific refspecs (e.g. PR/MR heads) into FETCH_HEAD or named local refs.
    pub fn fetch_refspecs_with_auth(
        repo: &git2::Repository,
        remote_name: &str,
        refspecs: &[&str],
        progress: Option<ProgressCallback>,
        auth: Option<AuthCredentials>,
    ) -> Result<()> {
        let mut remote = repo.find_remote(remote_name)?;
        let cbs = Self::callbacks_with_auth(progress, auth);
        let mut opts = FetchOptions::new();
        opts.remote_callbacks(cbs);
        remote.fetch(refspecs, Some(&mut opts), None)?;
        Ok(())
    }

    /// Push to a remote.
    pub fn push(repo: &git2::Repository, remote_name: &str, refspecs: &[&str],
                progress: Option<ProgressCallback>) -> Result<()> {
        Self::push_with_auth(repo, remote_name, refspecs, progress, None)
    }

    /// Push to a remote using optional explicit credentials.
    pub fn push_with_auth(
        repo: &git2::Repository,
        remote_name: &str,
        refspecs: &[&str],
        progress: Option<ProgressCallback>,
        auth: Option<AuthCredentials>,
    ) -> Result<()> {
        let mut remote = repo.find_remote(remote_name)?;
        let mut cbs = Self::callbacks_with_auth(None, auth);
        if let Some(progress) = progress {
            cbs.push_transfer_progress(move |current, total, _bytes| {
                progress(TransferState::Pushing, current, total);
            });
        }
        let mut opts = PushOptions::new();
        opts.remote_callbacks(cbs);
        remote.push(refspecs, Some(&mut opts))?;
        Ok(())
    }

    /// Clone a repository.
    pub fn clone_repo(url: &str, path: &std::path::Path, bare: bool,
                      progress: Option<ProgressCallback>) -> Result<git2::Repository> {
        Self::clone_repo_with_auth(url, path, bare, progress, None)
    }

    /// Clone a repository using optional explicit credentials.
    pub fn clone_repo_with_auth(
        url: &str,
        path: &std::path::Path,
        bare: bool,
        progress: Option<ProgressCallback>,
        auth: Option<AuthCredentials>,
    ) -> Result<git2::Repository> {
        let cbs = Self::callbacks_with_auth(progress, auth);
        let mut opts = FetchOptions::new();
        opts.remote_callbacks(cbs);
        let mut builder = git2::build::RepoBuilder::new();
        builder.fetch_options(opts);
        if bare { builder.bare(true); }
        let repo = builder.clone(url, path)?;
        Ok(repo)
    }

    /// Add a new remote.
    pub fn add(repo: &git2::Repository, name: &str, url: &str) -> Result<RemoteInfo> {
        let remote = repo.remote(name, url)?;
        Ok(RemoteInfo {
            name: name.to_string(),
            url: remote.url().unwrap_or("").to_string(),
            push_url: None,
        })
    }

    /// Delete a remote.
    pub fn delete(repo: &git2::Repository, name: &str) -> Result<()> {
        repo.remote_delete(name)?;
        Ok(())
    }

    /// Rename a remote.
    pub fn rename(repo: &git2::Repository, old_name: &str, new_name: &str) -> Result<()> {
        repo.remote_rename(old_name, new_name)?;
        Ok(())
    }

    /// Set the URL of a remote.
    pub fn set_url(repo: &git2::Repository, name: &str, url: &str) -> Result<()> {
        repo.remote_set_url(name, url)?;
        Ok(())
    }
}
