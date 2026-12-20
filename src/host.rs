// BM::GitClient — GitHub & GitLab host integration, accounts, and REST API client
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::conf::portable;
use crate::cred::store::CredentialStore;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use url::Url;

const USER_AGENT: &str = concat!("BM-GitClient/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HostKind {
    GitHub,
    GitLab,
    Bitbucket,
    Gitea,
}

impl HostKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Bitbucket => "Bitbucket",
            Self::Gitea => "Gitea",
        }
    }

    pub fn is_api_supported(&self) -> bool {
        matches!(self, Self::GitHub | Self::GitLab)
    }

    pub fn default_url(&self) -> &'static str {
        match self {
            Self::GitHub => "https://github.com",
            Self::GitLab => "https://gitlab.com",
            Self::Bitbucket => "https://bitbucket.org",
            Self::Gitea => "",
        }
    }

    pub fn token_page_url(&self, host_url: &str) -> String {
        let base = normalize_web_base(self, host_url);
        match self {
            Self::GitHub => format!(
                "{}/settings/tokens/new?scopes=repo,read:user,write:public_key&description=BM-GitClient",
                base
            ),
            Self::GitLab => format!(
                "{}/-/user_settings/personal_access_tokens?name=BM-GitClient&scopes=api,read_repository,write_repository",
                base
            ),
            _ => base,
        }
    }

    pub fn pr_term_singular(&self) -> &'static str {
        match self {
            Self::GitLab => "Merge Request",
            _ => "Pull Request",
        }
    }

    pub fn pr_term_plural(&self) -> &'static str {
        match self {
            Self::GitLab => "Merge Requests",
            _ => "Pull Requests",
        }
    }
}

/// Connected hosting account (stored cleanly in `accounts.json`; tokens stay in `host_tokens.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Account {
    #[serde(default)]
    pub id: String,
    pub kind: HostKind,
    pub username: String,
    #[serde(alias = "host_url")]
    pub url: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub web_url: String,
    #[serde(default = "default_true")]
    pub prefer_ssh: bool,
    #[serde(default = "default_true")]
    pub sync_git_credentials: bool,
}

fn default_true() -> bool {
    true
}

impl Account {
    pub fn with_url(kind: HostKind, username: &str, host_url: &str) -> Self {
        let normalized_url = normalize_web_base(&kind, host_url);
        let id = build_account_id(kind, &normalized_url, username);
        Self {
            id,
            kind,
            username: username.trim().to_string(),
            url: normalized_url,
            display_name: String::new(),
            email: String::new(),
            web_url: String::new(),
            prefer_ssh: true,
            sync_git_credentials: true,
        }
    }

    pub fn ensure_id(&mut self) {
        self.url = normalize_web_base(&self.kind, &self.url);
        if self.id.is_empty() {
            self.id = build_account_id(self.kind, &self.url, &self.username);
        }
    }

    pub fn host(&self) -> String {
        extract_host_from_base(&self.url)
    }

    pub fn web_base_url(&self) -> String {
        normalize_web_base(&self.kind, &self.url)
    }

    pub fn api_base_url(&self) -> String {
        api_base_for(self.kind, &self.web_base_url())
    }

    pub fn label(&self) -> String {
        let host = self.host();
        if self.username.is_empty() {
            format!("{} ({})", self.kind.name(), host)
        } else {
            format!("{} — @{} ({})", self.kind.name(), self.username, host)
        }
    }

    pub fn git_username(&self) -> String {
        if !self.username.trim().is_empty() {
            self.username.trim().to_string()
        } else {
            match self.kind {
                HostKind::GitLab => "oauth2".to_string(),
                _ => "x-access-token".to_string(),
            }
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct TokenFile {
    #[serde(default)]
    tokens: BTreeMap<String, String>,
}

/// Manages connected GitHub/GitLab accounts and their stored tokens.
#[derive(Debug, Default)]
pub struct AccountManager {
    accounts: Vec<Account>,
    tokens: BTreeMap<String, String>,
    accounts_path: PathBuf,
    tokens_path: PathBuf,
}

impl AccountManager {
    pub fn load() -> Self {
        Self::load_from_dir(portable::config_dir())
    }

    pub fn load_from_dir(dir: PathBuf) -> Self {
        let accounts_path = dir.join("accounts.json");
        let tokens_path = dir.join("host_tokens.json");

        #[derive(Default, Deserialize)]
        struct DiskAccounts {
            #[serde(default)]
            accounts: Vec<Account>,
        }

        let mut accounts: Vec<Account> = std::fs::read_to_string(&accounts_path)
            .ok()
            .and_then(|s| serde_json::from_str::<DiskAccounts>(&s).ok())
            .map(|d| d.accounts)
            .unwrap_or_default();

        for acc in &mut accounts {
            acc.ensure_id();
        }

        let tokens: BTreeMap<String, String> = std::fs::read_to_string(&tokens_path)
            .ok()
            .and_then(|s| serde_json::from_str::<TokenFile>(&s).ok())
            .map(|t| t.tokens)
            .unwrap_or_default();

        Self {
            accounts,
            tokens,
            accounts_path,
            tokens_path,
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(p) = self.accounts_path.parent() {
            std::fs::create_dir_all(p)?;
        }

        #[derive(Serialize)]
        struct DiskAccounts<'a> {
            accounts: &'a [Account],
        }

        let json = serde_json::to_string_pretty(&DiskAccounts {
            accounts: &self.accounts,
        })
        .map_err(std::io::Error::other)?;
        std::fs::write(&self.accounts_path, json)?;

        let tok_json = serde_json::to_string_pretty(&TokenFile {
            tokens: self.tokens.clone(),
        })
        .map_err(std::io::Error::other)?;
        std::fs::write(&self.tokens_path, tok_json)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &self.tokens_path,
                std::fs::Permissions::from_mode(0o600),
            );
        }
        Ok(())
    }

    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    pub fn find_by_id(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn find_for_host(&self, host: &str) -> Option<&Account> {
        let host_l = host.trim().to_ascii_lowercase();
        self.accounts
            .iter()
            .find(|a| a.host().eq_ignore_ascii_case(&host_l))
    }

    pub fn token_for(&self, account_id: &str) -> Option<&str> {
        self.tokens
            .get(account_id)
            .map(String::as_str)
            .filter(|t| !t.trim().is_empty())
    }

    pub fn upsert_account(&mut self, mut account: Account, token: &str) -> std::io::Result<String> {
        account.ensure_id();
        let trimmed_tok = token.trim().to_string();
        let id = account.id.clone();

        if let Some(existing) = self.accounts.iter_mut().find(|a| {
            a.id == id
                || (a.kind == account.kind
                    && a.host().eq_ignore_ascii_case(&account.host())
                    && a.username.eq_ignore_ascii_case(&account.username))
        }) {
            let preserve_id = existing.id.clone();
            account.id = preserve_id;
            *existing = account.clone();
        } else {
            self.accounts.push(account.clone());
        }

        let effective_id = account.id.clone();
        if !trimmed_tok.is_empty() {
            self.tokens.insert(effective_id.clone(), trimmed_tok.clone());
            if account.sync_git_credentials {
                let _ = CredentialStore::default().store(
                    &account.web_base_url(),
                    &account.git_username(),
                    &trimmed_tok,
                );
            }
        }
        self.save()?;
        Ok(effective_id)
    }

    pub fn set_preferences(
        &mut self,
        account_id: &str,
        prefer_ssh: bool,
        sync_git_credentials: bool,
    ) -> std::io::Result<()> {
        let mut updated: Option<Account> = None;
        if let Some(acc) = self.accounts.iter_mut().find(|a| a.id == account_id) {
            acc.prefer_ssh = prefer_ssh;
            acc.sync_git_credentials = sync_git_credentials;
            updated = Some(acc.clone());
        }
        if let Some(acc) = updated {
            if sync_git_credentials {
                if let Some(tok) = self.tokens.get(&acc.id) {
                    let _ = CredentialStore::default().store(
                        &acc.web_base_url(),
                        &acc.git_username(),
                        tok,
                    );
                }
            }
            self.save()?;
        }
        Ok(())
    }

    pub fn remove(&mut self, account_id: &str) -> std::io::Result<Option<Account>> {
        let idx = self.accounts.iter().position(|a| a.id == account_id);
        let removed = idx.map(|i| self.accounts.remove(i));
        self.tokens.remove(account_id);
        if let Some(ref acc) = removed {
            if acc.sync_git_credentials {
                let _ =
                    CredentialStore::default().remove(&acc.web_base_url(), &acc.git_username());
            }
        }
        self.save()?;
        Ok(removed)
    }

    /// Resolve HTTP(S) git credentials `(username, token)` for a repository URL if a matching
    /// connected GitHub/GitLab account exists.
    pub fn resolve_git_credentials(&self, remote_url: &str) -> Option<(String, String)> {
        let parsed = Url::parse(remote_url).ok()?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if scheme != "https" && scheme != "http" {
            return None;
        }
        let host = parsed.host_str()?.to_ascii_lowercase();
        for acc in &self.accounts {
            if acc.host().eq_ignore_ascii_case(&host) {
                if let Some(tok) = self.token_for(&acc.id) {
                    return Some((acc.git_username(), tok.to_string()));
                }
            }
        }
        None
    }

    /// Convenience helper for background `git2` credential callbacks.
    pub fn resolve_git_credentials_from_disk(remote_url: &str) -> Option<(String, String)> {
        Self::load().resolve_git_credentials(remote_url)
    }
}

/// Detected GitHub/GitLab hosting coordinates for an active repository remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteHostRepo {
    pub kind: HostKind,
    pub host: String,
    pub web_base_url: String,
    pub api_base_url: String,
    pub owner_repo: String,
    pub remote_name: String,
}

impl RemoteHostRepo {
    pub fn web_repo_url(&self) -> String {
        format!("{}/{}", self.web_base_url, self.owner_repo)
    }

    pub fn commit_url(&self, sha: &str) -> String {
        match self.kind {
            HostKind::GitLab => format!("{}/-/commit/{}", self.web_repo_url(), sha),
            _ => format!("{}/commit/{}", self.web_repo_url(), sha),
        }
    }

    pub fn branch_url(&self, branch: &str) -> String {
        let encoded = url_encode_path_segments(branch);
        match self.kind {
            HostKind::GitLab => format!("{}/-/tree/{}", self.web_repo_url(), encoded),
            _ => format!("{}/tree/{}", self.web_repo_url(), encoded),
        }
    }

    pub fn pulls_url(&self) -> String {
        match self.kind {
            HostKind::GitLab => format!("{}/-/merge_requests", self.web_repo_url()),
            _ => format!("{}/pulls", self.web_repo_url()),
        }
    }

    pub fn issues_url(&self) -> String {
        match self.kind {
            HostKind::GitLab => format!("{}/-/issues", self.web_repo_url()),
            _ => format!("{}/issues", self.web_repo_url()),
        }
    }

    pub fn pipelines_url(&self) -> String {
        match self.kind {
            HostKind::GitLab => format!("{}/-/pipelines", self.web_repo_url()),
            _ => format!("{}/actions", self.web_repo_url()),
        }
    }

    pub fn pr_item_url(&self, number: u64) -> String {
        match self.kind {
            HostKind::GitLab => {
                format!("{}/-/merge_requests/{}", self.web_repo_url(), number)
            }
            _ => format!("{}/pull/{}", self.web_repo_url(), number),
        }
    }

    pub fn new_pr_url(&self, source_branch: &str, target_branch: Option<&str>) -> String {
        match self.kind {
            HostKind::GitLab => {
                let mut url = format!(
                    "{}/-/merge_requests/new?merge_request%5Bsource_branch%5D={}",
                    self.web_repo_url(),
                    url_encode(source_branch)
                );
                if let Some(base) = target_branch.filter(|b| !b.trim().is_empty()) {
                    url.push_str("&merge_request%5Btarget_branch%5D=");
                    url.push_str(&url_encode(base));
                }
                url
            }
            _ => {
                let src = url_encode_path_segments(source_branch);
                if let Some(base) = target_branch.filter(|b| !b.trim().is_empty()) {
                    let b_enc = url_encode_path_segments(base);
                    format!(
                        "{}/compare/{}...{}?expand=1",
                        self.web_repo_url(),
                        b_enc,
                        src
                    )
                } else {
                    format!("{}/compare/{}?expand=1", self.web_repo_url(), src)
                }
            }
        }
    }

    /// Return the remote ref path for PR/MR `number` (`refs/pull/<n>/head` or `refs/merge-requests/<n>/head`).
    pub fn pr_remote_ref(&self, number: u64) -> String {
        match self.kind {
            HostKind::GitLab => format!("refs/merge-requests/{}/head", number),
            _ => format!("refs/pull/{}/head", number),
        }
    }

    /// Return `(local_branch_name, fetch_refspec)` for checking out PR/MR `number` cleanly.
    pub fn pr_fetch_refspec(&self, number: u64, head_ref: &str) -> (String, String) {
        let prefix = match self.kind {
            HostKind::GitLab => "mr",
            _ => "pr",
        };
        let remote_ref = self.pr_remote_ref(number);
        let slug = sanitize_branch_slug(head_ref);
        let local_branch = if slug.is_empty() {
            format!("{}/{}", prefix, number)
        } else {
            format!("{}/{}-{}", prefix, number, slug)
        };
        let refspec = format!("+{}:refs/heads/{}", remote_ref, local_branch);
        (local_branch, refspec)
    }
}

/// Inspect a remote URL and resolve its GitHub/GitLab host metadata.
pub fn parse_remote_host(
    remote_name: &str,
    url: &str,
    accounts: &[Account],
) -> Option<RemoteHostRepo> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (scheme, host, raw_path) = parse_git_url_parts(trimmed)?;
    let matched_acc = accounts
        .iter()
        .find(|a| a.host().eq_ignore_ascii_case(&host));

    let kind = if let Some(acc) = matched_acc {
        if !acc.kind.is_api_supported() {
            return None;
        }
        acc.kind
    } else {
        let host_l = host.to_ascii_lowercase();
        if host_l == "github.com" || host_l.ends_with(".github.com") || host_l.contains("github") {
            HostKind::GitHub
        } else if host_l == "gitlab.com"
            || host_l.ends_with(".gitlab.com")
            || host_l.contains("gitlab")
        {
            HostKind::GitLab
        } else {
            return None;
        }
    };

    let owner_repo = raw_path
        .trim_start_matches('/')
        .trim_end_matches('/')
        .strip_suffix(".git")
        .unwrap_or(raw_path.trim_start_matches('/').trim_end_matches('/'))
        .to_string();

    if !owner_repo.contains('/') {
        return None;
    }

    let web_base_url = if let Some(acc) = matched_acc {
        acc.web_base_url()
    } else {
        let web_scheme = if scheme == "http" { "http" } else { "https" };
        format!("{}://{}", web_scheme, host)
    };
    let api_base_url = api_base_for(kind, &web_base_url);

    Some(RemoteHostRepo {
        kind,
        host,
        web_base_url,
        api_base_url,
        owner_repo,
        remote_name: remote_name.to_string(),
    })
}

fn parse_git_url_parts(raw: &str) -> Option<(String, String, String)> {
    if let Ok(parsed) = Url::parse(raw) {
        if let Some(host) = parsed.host_str() {
            return Some((
                parsed.scheme().to_ascii_lowercase(),
                host.to_ascii_lowercase(),
                parsed.path().to_string(),
            ));
        }
    }
    // SCP-like SSH syntax: git@github.com:owner/repo.git
    if !raw.contains("://") {
        if let Some((left, path)) = raw.split_once(':') {
            let host = left.rsplit_once('@').map(|(_, h)| h).unwrap_or(left).trim();
            if !host.is_empty() && !host.contains('/') && !host.contains('\\') {
                return Some((
                    "ssh".to_string(),
                    host.to_ascii_lowercase(),
                    path.to_string(),
                ));
            }
        }
    }
    None
}

// Remote API data models

#[derive(Debug, Clone)]
pub struct VerifiedUser {
    pub username: String,
    pub display_name: String,
    pub email: String,
    pub web_url: String,
}

#[derive(Debug, Clone)]
pub struct RemoteRepo {
    pub name: String,
    pub full_name: String,
    pub description: String,
    pub default_branch: String,
    pub visibility: String,
    pub is_private: bool,
    pub is_fork: bool,
    pub stars: u64,
    pub clone_https_url: String,
    pub clone_ssh_url: String,
    pub web_url: String,
    pub updated_at: String,
}

impl RemoteRepo {
    pub fn preferred_clone_url(&self, prefer_ssh: bool) -> &str {
        if prefer_ssh && !self.clone_ssh_url.is_empty() {
            &self.clone_ssh_url
        } else if !self.clone_https_url.is_empty() {
            &self.clone_https_url
        } else {
            &self.clone_ssh_url
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrFilterState {
    #[default]
    Open,
    Closed,
    Merged,
    All,
}

impl PrFilterState {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Closed => "Closed",
            Self::Merged => "Merged",
            Self::All => "All",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PullRequestSummary {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub state: String,
    pub draft: bool,
    pub author: String,
    pub head_ref: String,
    pub base_ref: String,
    pub head_sha: String,
    pub web_url: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CreatePrRequest {
    pub title: String,
    pub body: String,
    pub head_branch: String,
    pub base_branch: String,
    pub draft: bool,
}

#[derive(Debug, Clone)]
pub struct CreateRepoRequest {
    pub name: String,
    pub description: String,
    pub private: bool,
}

/// Async result messages delivered back to the UI thread from background host API requests.
#[derive(Debug, Clone)]
pub enum HostApiOutcome {
    AccountVerified {
        kind: HostKind,
        host_url: String,
        token: String,
        user: VerifiedUser,
        prefer_ssh: bool,
        sync_git_credentials: bool,
    },
    AccountTested {
        account_id: String,
        user: VerifiedUser,
    },
    ReposLoaded {
        account_id: String,
        repos: Vec<RemoteRepo>,
    },
    PullRequestsLoaded {
        owner_repo: String,
        prs: Vec<PullRequestSummary>,
    },
    PullRequestCreated {
        owner_repo: String,
        pr: PullRequestSummary,
    },
    RepositoryCreated {
        account_id: String,
        repo: RemoteRepo,
        remote_name: String,
        push_after_create: bool,
        repo_path: Option<PathBuf>,
    },
    SshKeyUploaded {
        account_label: String,
        key_title: String,
    },
    Error {
        context: String,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostApiContext {
    SettingsAccount,
    CloneRepos,
    PullRequests,
    CreateRepo,
    SshKeyUpload,
}

// URL normalization & encoding helpers

pub fn normalize_web_base(kind: &HostKind, raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return kind.default_url().to_string();
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{}", trimmed)
    };
    let lower = with_scheme.to_ascii_lowercase();
    if *kind == HostKind::GitHub && lower == "https://api.github.com" {
        return "https://github.com".to_string();
    }
    if let Some(stripped) = with_scheme.strip_suffix("/api/v4") {
        return stripped.to_string();
    }
    if let Some(stripped) = with_scheme.strip_suffix("/api/v3") {
        return stripped.to_string();
    }
    with_scheme
}

pub fn api_base_for(kind: HostKind, web_base_url: &str) -> String {
    let base = normalize_web_base(&kind, web_base_url);
    match kind {
        HostKind::GitHub => {
            if extract_host_from_base(&base).eq_ignore_ascii_case("github.com") {
                "https://api.github.com".to_string()
            } else {
                format!("{}/api/v3", base)
            }
        }
        HostKind::GitLab => format!("{}/api/v4", base),
        _ => base,
    }
}

fn extract_host_from_base(url: &str) -> String {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| {
            url.trim()
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .split('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        })
}

fn build_account_id(kind: HostKind, web_base: &str, username: &str) -> String {
    let host = extract_host_from_base(web_base);
    let user = username.trim().to_ascii_lowercase();
    format!("{}:{}@{}", kind.name().to_ascii_lowercase(), user, host)
}

fn sanitize_branch_slug(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    cleaned.trim_matches(['-', '.', '/']).to_string()
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", byte));
            }
        }
    }
    out
}

fn url_encode_path_segments(path: &str) -> String {
    path.split('/')
        .map(url_encode)
        .collect::<Vec<_>>()
        .join("/")
}

// Secure curl HTTP transport

fn curl_escape_quoted(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 4);
    for c in val.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        if c != '\n' && c != '\r' {
            out.push(c);
        }
    }
    out
}

fn host_http_request(
    kind: HostKind,
    method: &str,
    url: &str,
    token: &str,
    json_body: Option<&str>,
) -> Result<String, String> {
    let mut cfg = String::from(
        "silent\nshow-error\nlocation\nconnect-timeout = 10\nmax-time = 25\n",
    );
    cfg.push_str(&format!(
        "header = \"User-Agent: {}\"\n",
        curl_escape_quoted(USER_AGENT)
    ));
    match kind {
        HostKind::GitHub => {
            cfg.push_str("header = \"Accept: application/vnd.github+json\"\n");
            cfg.push_str("header = \"X-GitHub-Api-Version: 2022-11-28\"\n");
            if !token.trim().is_empty() {
                cfg.push_str(&format!(
                    "header = \"Authorization: Bearer {}\"\n",
                    curl_escape_quoted(token.trim())
                ));
            }
        }
        HostKind::GitLab => {
            cfg.push_str("header = \"Accept: application/json\"\n");
            if !token.trim().is_empty() {
                cfg.push_str(&format!(
                    "header = \"PRIVATE-TOKEN: {}\"\n",
                    curl_escape_quoted(token.trim())
                ));
            }
        }
        _ => {
            cfg.push_str("header = \"Accept: application/json\"\n");
        }
    }
    if json_body.is_some() {
        cfg.push_str("header = \"Content-Type: application/json\"\n");
    }

    let mut cmd = Command::new("curl");
    cmd.args(["-K", "-", "--request", method, "--write-out", "\n%{http_code}"]);
    if let Some(body) = json_body {
        cmd.args(["--data-raw", body]);
    }
    cmd.arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to invoke curl (is curl installed?): {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(cfg.as_bytes())
            .map_err(|e| format!("Failed to write request headers to curl: {}", e))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed waiting for curl response: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("HTTP request failed with exit code {}", output.status)
        } else {
            stderr
        });
    }

    let raw = String::from_utf8_lossy(&output.stdout).into_owned();
    let (body, code_str) = match raw.rsplit_once('\n') {
        Some((b, c)) => (b, c.trim()),
        None => ("", raw.trim()),
    };
    let status: u16 = code_str.parse().unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(format_api_error(kind, status, body));
    }

    Ok(body.to_string())
}

fn format_api_error(kind: HostKind, status: u16, body: &str) -> String {
    let api_msg = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .or_else(|| v.get("error_description"))
                .or_else(|| v.get("error"))
                .and_then(|m| {
                    m.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| Some(m.to_string()))
                })
        })
        .unwrap_or_else(|| {
            let trimmed = body.trim();
            if trimmed.len() > 200 {
                format!("{}…", &trimmed[..200])
            } else {
                trimmed.to_string()
            }
        });

    let hint = match (status, kind) {
        (401, HostKind::GitHub) => " — check token validity (needs scopes: repo, read:user)",
        (401, HostKind::GitLab) => {
            " — check Personal Access Token (needs scopes: api, read_repository, write_repository)"
        }
        (403, HostKind::GitHub) => " — insufficient permissions or API rate limit",
        (404, _) => " — endpoint or repository not found (check Host URL and repository visibility)",
        _ => "",
    };

    if api_msg.is_empty() {
        format!("{} HTTP {}{}", kind.name(), status, hint)
    } else {
        format!("{} HTTP {}: {}{}", kind.name(), status, api_msg, hint)
    }
}

// REST API operations & JSON parsers

pub fn verify_account(
    kind: HostKind,
    host_url: &str,
    token: &str,
) -> Result<VerifiedUser, String> {
    if !kind.is_api_supported() {
        return Err(format!("{} API integration is not supported", kind.name()));
    }
    if token.trim().is_empty() {
        return Err("Personal Access Token cannot be empty".to_string());
    }
    let api_base = api_base_for(kind, host_url);
    let url = format!("{}/user", api_base);
    let body = host_http_request(kind, "GET", &url, token, None)?;
    parse_verified_user(kind, &body)
}

pub fn list_repositories(
    account: &Account,
    token: &str,
    search: &str,
) -> Result<Vec<RemoteRepo>, String> {
    let api_base = account.api_base_url();
    let q = search.trim();
    match account.kind {
        HostKind::GitHub => {
            let url = format!(
                "{}/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
                api_base
            );
            let body = host_http_request(HostKind::GitHub, "GET", &url, token, None)?;
            let mut repos = parse_github_repos(&body)?;
            if !q.is_empty() {
                let q_low = q.to_ascii_lowercase();
                repos.retain(|r| {
                    r.full_name.to_ascii_lowercase().contains(&q_low)
                        || r.description.to_ascii_lowercase().contains(&q_low)
                });
            }
            Ok(repos)
        }
        HostKind::GitLab => {
            let mut url = format!(
                "{}/projects?membership=true&order_by=last_activity_at&sort=desc&per_page=100",
                api_base
            );
            if !q.is_empty() {
                url.push_str("&search=");
                url.push_str(&url_encode(q));
            }
            let body = host_http_request(HostKind::GitLab, "GET", &url, token, None)?;
            parse_gitlab_projects(&body)
        }
        other => Err(format!("{} repository listing is not supported", other.name())),
    }
}

pub fn list_pull_requests(
    host_repo: &RemoteHostRepo,
    token: &str,
    filter: PrFilterState,
) -> Result<Vec<PullRequestSummary>, String> {
    match host_repo.kind {
        HostKind::GitHub => {
            let gh_state = match filter {
                PrFilterState::Open => "open",
                PrFilterState::Closed | PrFilterState::Merged => "closed",
                PrFilterState::All => "all",
            };
            let url = format!(
                "{}/repos/{}/pulls?state={}&per_page=50&sort=updated&direction=desc",
                host_repo.api_base_url, host_repo.owner_repo, gh_state
            );
            let body = host_http_request(HostKind::GitHub, "GET", &url, token, None)?;
            let mut list = parse_github_pulls(&body)?;
            if filter == PrFilterState::Merged {
                list.retain(|p| p.state.eq_ignore_ascii_case("merged"));
            } else if filter == PrFilterState::Closed {
                list.retain(|p| !p.state.eq_ignore_ascii_case("merged"));
            }
            Ok(list)
        }
        HostKind::GitLab => {
            let gl_state = match filter {
                PrFilterState::Open => "opened",
                PrFilterState::Closed => "closed",
                PrFilterState::Merged => "merged",
                PrFilterState::All => "all",
            };
            let proj = url_encode(&host_repo.owner_repo);
            let url = format!(
                "{}/projects/{}/merge_requests?state={}&per_page=50&order_by=updated_at",
                host_repo.api_base_url, proj, gl_state
            );
            let body = host_http_request(HostKind::GitLab, "GET", &url, token, None)?;
            parse_gitlab_mrs(&body)
        }
        other => Err(format!("{} PR/MR listing is not supported", other.name())),
    }
}

pub fn create_pull_request(
    host_repo: &RemoteHostRepo,
    token: &str,
    req: &CreatePrRequest,
) -> Result<PullRequestSummary, String> {
    if req.title.trim().is_empty() {
        return Err("Title cannot be empty".to_string());
    }
    if req.head_branch.trim().is_empty() || req.base_branch.trim().is_empty() {
        return Err("Source and target branches are required".to_string());
    }
    match host_repo.kind {
        HostKind::GitHub => {
            let url = format!(
                "{}/repos/{}/pulls",
                host_repo.api_base_url, host_repo.owner_repo
            );
            let payload = serde_json::json!({
                "title": req.title.trim(),
                "body": req.body,
                "head": req.head_branch.trim(),
                "base": req.base_branch.trim(),
                "draft": req.draft,
            });
            let body = host_http_request(
                HostKind::GitHub,
                "POST",
                &url,
                token,
                Some(&payload.to_string()),
            )?;
            let raw: GitHubPrJson = serde_json::from_str(&body)
                .map_err(|e| format!("Failed to parse GitHub PR response: {}", e))?;
            Ok(raw.into_summary())
        }
        HostKind::GitLab => {
            let proj = url_encode(&host_repo.owner_repo);
            let url = format!(
                "{}/projects/{}/merge_requests",
                host_repo.api_base_url, proj
            );
            let title = if req.draft && !req.title.trim_start().starts_with("Draft:") {
                format!("Draft: {}", req.title.trim())
            } else {
                req.title.trim().to_string()
            };
            let payload = serde_json::json!({
                "title": title,
                "description": req.body,
                "source_branch": req.head_branch.trim(),
                "target_branch": req.base_branch.trim(),
            });
            let body = host_http_request(
                HostKind::GitLab,
                "POST",
                &url,
                token,
                Some(&payload.to_string()),
            )?;
            let raw: GitLabMrJson = serde_json::from_str(&body)
                .map_err(|e| format!("Failed to parse GitLab MR response: {}", e))?;
            Ok(raw.into_summary())
        }
        other => Err(format!("{} PR/MR creation is not supported", other.name())),
    }
}

pub fn create_repository(
    account: &Account,
    token: &str,
    req: &CreateRepoRequest,
) -> Result<RemoteRepo, String> {
    if req.name.trim().is_empty() {
        return Err("Repository name cannot be empty".to_string());
    }
    let api_base = account.api_base_url();
    match account.kind {
        HostKind::GitHub => {
            let url = format!("{}/user/repos", api_base);
            let payload = serde_json::json!({
                "name": req.name.trim(),
                "description": req.description.trim(),
                "private": req.private,
                "auto_init": false,
            });
            let body = host_http_request(
                HostKind::GitHub,
                "POST",
                &url,
                token,
                Some(&payload.to_string()),
            )?;
            let raw: GitHubRepoJson = serde_json::from_str(&body)
                .map_err(|e| format!("Failed to parse GitHub repo response: {}", e))?;
            Ok(raw.into_remote_repo())
        }
        HostKind::GitLab => {
            let url = format!("{}/projects", api_base);
            let payload = serde_json::json!({
                "name": req.name.trim(),
                "description": req.description.trim(),
                "visibility": if req.private { "private" } else { "public" },
            });
            let body = host_http_request(
                HostKind::GitLab,
                "POST",
                &url,
                token,
                Some(&payload.to_string()),
            )?;
            let raw: GitLabProjectJson = serde_json::from_str(&body)
                .map_err(|e| format!("Failed to parse GitLab project response: {}", e))?;
            Ok(raw.into_remote_repo())
        }
        other => Err(format!("{} repo creation is not supported", other.name())),
    }
}

pub fn upload_ssh_key(
    account: &Account,
    token: &str,
    title: &str,
    public_key: &str,
) -> Result<(), String> {
    let key_trimmed = public_key.trim();
    if key_trimmed.is_empty() {
        return Err("Public SSH key content is empty".to_string());
    }
    let clean_title = if title.trim().is_empty() {
        "BM-GitClient"
    } else {
        title.trim()
    };
    let api_base = account.api_base_url();
    let url = format!("{}/user/keys", api_base);
    let payload = serde_json::json!({
        "title": clean_title,
        "key": key_trimmed,
    });
    host_http_request(account.kind, "POST", &url, token, Some(&payload.to_string()))?;
    Ok(())
}

// Deserialization helpers (tested offline)

pub fn parse_verified_user(kind: HostKind, json: &str) -> Result<VerifiedUser, String> {
    match kind {
        HostKind::GitHub => {
            #[derive(Deserialize)]
            struct GhUser {
                login: String,
                #[serde(default)]
                name: Option<String>,
                #[serde(default)]
                email: Option<String>,
                #[serde(default)]
                html_url: Option<String>,
            }
            let u: GhUser = serde_json::from_str(json)
                .map_err(|e| format!("Invalid GitHub user payload: {}", e))?;
            Ok(VerifiedUser {
                username: u.login,
                display_name: u.name.unwrap_or_default(),
                email: u.email.unwrap_or_default(),
                web_url: u.html_url.unwrap_or_default(),
            })
        }
        HostKind::GitLab => {
            #[derive(Deserialize)]
            struct GlUser {
                username: String,
                #[serde(default)]
                name: Option<String>,
                #[serde(default)]
                email: Option<String>,
                #[serde(default)]
                web_url: Option<String>,
            }
            let u: GlUser = serde_json::from_str(json)
                .map_err(|e| format!("Invalid GitLab user payload: {}", e))?;
            Ok(VerifiedUser {
                username: u.username,
                display_name: u.name.unwrap_or_default(),
                email: u.email.unwrap_or_default(),
                web_url: u.web_url.unwrap_or_default(),
            })
        }
        _ => Err(format!("{} user parsing unsupported", kind.name())),
    }
}

#[derive(Deserialize)]
struct GitHubRepoJson {
    name: String,
    full_name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    fork: bool,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    clone_url: String,
    #[serde(default)]
    ssh_url: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    updated_at: Option<String>,
}

impl GitHubRepoJson {
    fn into_remote_repo(self) -> RemoteRepo {
        RemoteRepo {
            name: self.name,
            full_name: self.full_name,
            description: self.description.unwrap_or_default(),
            default_branch: self.default_branch.unwrap_or_else(|| "main".to_string()),
            visibility: if self.private {
                "private".to_string()
            } else {
                "public".to_string()
            },
            is_private: self.private,
            is_fork: self.fork,
            stars: self.stargazers_count,
            clone_https_url: self.clone_url,
            clone_ssh_url: self.ssh_url,
            web_url: self.html_url,
            updated_at: self.updated_at.unwrap_or_default(),
        }
    }
}

pub fn parse_github_repos(json: &str) -> Result<Vec<RemoteRepo>, String> {
    let raw: Vec<GitHubRepoJson> = serde_json::from_str(json)
        .map_err(|e| format!("Invalid GitHub repositories payload: {}", e))?;
    Ok(raw
        .into_iter()
        .map(GitHubRepoJson::into_remote_repo)
        .collect())
}

#[derive(Deserialize)]
struct GitLabProjectJson {
    name: String,
    path_with_namespace: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    visibility: Option<String>,
    #[serde(default)]
    forked_from_project: Option<serde_json::Value>,
    #[serde(default)]
    star_count: u64,
    #[serde(default)]
    http_url_to_repo: String,
    #[serde(default)]
    ssh_url_to_repo: String,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    last_activity_at: Option<String>,
}

impl GitLabProjectJson {
    fn into_remote_repo(self) -> RemoteRepo {
        let vis = self
            .visibility
            .unwrap_or_else(|| "private".to_string())
            .to_ascii_lowercase();
        RemoteRepo {
            name: self.name,
            full_name: self.path_with_namespace,
            description: self.description.unwrap_or_default(),
            default_branch: self.default_branch.unwrap_or_else(|| "main".to_string()),
            is_private: vis == "private",
            visibility: vis,
            is_fork: self.forked_from_project.is_some(),
            stars: self.star_count,
            clone_https_url: self.http_url_to_repo,
            clone_ssh_url: self.ssh_url_to_repo,
            web_url: self.web_url,
            updated_at: self.last_activity_at.unwrap_or_default(),
        }
    }
}

pub fn parse_gitlab_projects(json: &str) -> Result<Vec<RemoteRepo>, String> {
    let raw: Vec<GitLabProjectJson> = serde_json::from_str(json)
        .map_err(|e| format!("Invalid GitLab projects payload: {}", e))?;
    Ok(raw
        .into_iter()
        .map(GitLabProjectJson::into_remote_repo)
        .collect())
}

#[derive(Deserialize)]
struct GitHubPrUser {
    login: String,
}

#[derive(Deserialize)]
struct GitHubPrRef {
    #[serde(rename = "ref")]
    ref_name: String,
    #[serde(default)]
    sha: String,
}

#[derive(Deserialize)]
struct GitHubPrJson {
    number: u64,
    title: String,
    #[serde(default)]
    body: Option<String>,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    merged_at: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    user: Option<GitHubPrUser>,
    head: GitHubPrRef,
    base: GitHubPrRef,
}

impl GitHubPrJson {
    fn into_summary(self) -> PullRequestSummary {
        let state = if self.merged_at.is_some() {
            "merged".to_string()
        } else {
            self.state
        };
        PullRequestSummary {
            number: self.number,
            title: self.title,
            body: self.body.unwrap_or_default(),
            state,
            draft: self.draft,
            author: self.user.map(|u| u.login).unwrap_or_default(),
            head_ref: self.head.ref_name,
            base_ref: self.base.ref_name,
            head_sha: self.head.sha,
            web_url: self.html_url,
            updated_at: self.updated_at.unwrap_or_default(),
        }
    }
}

pub fn parse_github_pulls(json: &str) -> Result<Vec<PullRequestSummary>, String> {
    let raw: Vec<GitHubPrJson> = serde_json::from_str(json)
        .map_err(|e| format!("Invalid GitHub PR payload: {}", e))?;
    Ok(raw
        .into_iter()
        .map(GitHubPrJson::into_summary)
        .collect())
}

#[derive(Deserialize)]
struct GitLabMrAuthor {
    username: String,
}

#[derive(Deserialize)]
struct GitLabMrJson {
    iid: u64,
    title: String,
    #[serde(default)]
    description: Option<String>,
    state: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    work_in_progress: bool,
    #[serde(default)]
    web_url: String,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    author: Option<GitLabMrAuthor>,
    #[serde(default)]
    source_branch: String,
    #[serde(default)]
    target_branch: String,
    #[serde(default)]
    sha: Option<String>,
}

impl GitLabMrJson {
    fn into_summary(self) -> PullRequestSummary {
        PullRequestSummary {
            number: self.iid,
            title: self.title,
            body: self.description.unwrap_or_default(),
            state: self.state,
            draft: self.draft || self.work_in_progress,
            author: self.author.map(|a| a.username).unwrap_or_default(),
            head_ref: self.source_branch,
            base_ref: self.target_branch,
            head_sha: self.sha.unwrap_or_default(),
            web_url: self.web_url,
            updated_at: self.updated_at.unwrap_or_default(),
        }
    }
}

pub fn parse_gitlab_mrs(json: &str) -> Result<Vec<PullRequestSummary>, String> {
    let raw: Vec<GitLabMrJson> = serde_json::from_str(json)
        .map_err(|e| format!("Invalid GitLab MR payload: {}", e))?;
    Ok(raw
        .into_iter()
        .map(GitLabMrJson::into_summary)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bm_git_host_{}_{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn parse_remote_host_handles_github_gitlab_and_self_hosted_accounts() {
        let custom_gl = Account::with_url(HostKind::GitLab, "alice", "https://git.corp.example");
        let accounts = vec![custom_gl];

        let gh_ssh = parse_remote_host("origin", "git@github.com:rust-lang/git2-rs.git", &accounts)
            .expect("github ssh");
        assert_eq!(gh_ssh.kind, HostKind::GitHub);
        assert_eq!(gh_ssh.owner_repo, "rust-lang/git2-rs");
        assert_eq!(gh_ssh.web_repo_url(), "https://github.com/rust-lang/git2-rs");
        assert_eq!(
            gh_ssh.commit_url("abc1234"),
            "https://github.com/rust-lang/git2-rs/commit/abc1234"
        );
        assert_eq!(
            gh_ssh.new_pr_url("feat/auth", Some("main")),
            "https://github.com/rust-lang/git2-rs/compare/main...feat/auth?expand=1"
        );
        assert_eq!(
            gh_ssh.pr_item_url(42),
            "https://github.com/rust-lang/git2-rs/pull/42"
        );
        assert_eq!(
            gh_ssh.pr_fetch_refspec(42, "feat/host-ui"),
            (
                "pr/42-feat-host-ui".to_string(),
                "+refs/pull/42/head:refs/heads/pr/42-feat-host-ui".to_string()
            )
        );

        let gl_nested = parse_remote_host(
            "upstream",
            "https://git.corp.example/platform/core/service.git",
            &accounts,
        )
        .expect("custom gitlab");
        assert_eq!(gl_nested.kind, HostKind::GitLab);
        assert_eq!(gl_nested.owner_repo, "platform/core/service");
        assert_eq!(
            gl_nested.api_base_url,
            "https://git.corp.example/api/v4"
        );
        assert_eq!(
            gl_nested.commit_url("deadbeef"),
            "https://git.corp.example/platform/core/service/-/commit/deadbeef"
        );
        assert_eq!(
            gl_nested.pr_fetch_refspec(9, "fix/bug"),
            (
                "mr/9-fix-bug".to_string(),
                "+refs/merge-requests/9/head:refs/heads/mr/9-fix-bug".to_string()
            )
        );
        assert!(parse_remote_host("local", "/tmp/bare.git", &accounts).is_none());
    }

    #[test]
    fn account_manager_persists_accounts_tokens_and_resolves_git_https_auth() {
        let dir = temp_test_dir("acct_mgr");
        let mut mgr = AccountManager::load_from_dir(dir.clone());
        let mut acc = Account::with_url(HostKind::GitLab, "alice", "gitlab.internal.org");
        acc.sync_git_credentials = false;
        acc.prefer_ssh = false;
        let id = mgr.upsert_account(acc, "glpat-secret-xyz").unwrap();

        let reloaded = AccountManager::load_from_dir(dir.clone());
        assert_eq!(reloaded.accounts().len(), 1);
        assert_eq!(reloaded.token_for(&id), Some("glpat-secret-xyz"));
        assert_eq!(
            reloaded.resolve_git_credentials("https://gitlab.internal.org/team/repo.git"),
            Some(("alice".to_string(), "glpat-secret-xyz".to_string()))
        );
        assert!(reloaded
            .resolve_git_credentials("git@gitlab.internal.org:team/repo.git")
            .is_none());

        let mut mgr2 = reloaded;
        mgr2.remove(&id).unwrap();
        let after_rm = AccountManager::load_from_dir(dir.clone());
        assert!(after_rm.accounts().is_empty());
        assert!(after_rm.token_for(&id).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_and_gitlab_json_parsers_handle_real_payload_shapes() {
        let gh_user = parse_verified_user(
            HostKind::GitHub,
            r#"{"login":"octocat","name":"The Octocat","email":"octo@github.com","html_url":"https://github.com/octocat"}"#,
        )
        .unwrap();
        assert_eq!(gh_user.username, "octocat");
        assert_eq!(gh_user.display_name, "The Octocat");

        let gl_repos = parse_gitlab_projects(
            r#"[{"name":"client","path_with_namespace":"bm/client","description":"Rust Git UI","default_branch":"main","visibility":"internal","star_count":12,"http_url_to_repo":"https://gitlab.com/bm/client.git","ssh_url_to_repo":"git@gitlab.com:bm/client.git","web_url":"https://gitlab.com/bm/client","last_activity_at":"2026-12-01T10:00:00Z"}]"#,
        )
        .unwrap();
        assert_eq!(gl_repos.len(), 1);
        assert_eq!(gl_repos[0].visibility, "internal");
        assert!(!gl_repos[0].is_private);
        assert_eq!(
            gl_repos[0].preferred_clone_url(true),
            "git@gitlab.com:bm/client.git"
        );

        let gh_prs = parse_github_pulls(
            r#"[{"number":15,"title":"Add host tab","body":"Works","state":"closed","draft":false,"merged_at":"2026-12-10T12:00:00Z","html_url":"https://github.com/a/b/pull/15","user":{"login":"alice"},"head":{"ref":"feat/host","sha":"abc"},"base":{"ref":"main"}}]"#,
        )
        .unwrap();
        assert_eq!(gh_prs[0].state, "merged");
        assert_eq!(gh_prs[0].head_ref, "feat/host");
    }
}
