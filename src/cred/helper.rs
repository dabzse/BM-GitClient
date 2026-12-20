// BM::GitClient — Credential Helper
//
// Ported from src/cred/CredentialHelper.h/.cpp
// Dispatches to the appropriate credential backend.
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::store::CredentialStore;
use std::process::Command;

/// Credential backend type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialBackend {
    /// In-memory cache (credentials lost on restart).
    Cache,
    /// git-credential-store (~/.git-credentials file).
    Store,
    /// External helper (osxkeychain, wincred, libsecret, etc.)
    External(String),
}

/// Information about an available credential helper.
#[derive(Debug, Clone)]
pub struct HelperInfo {
    pub name: String,
    pub description: String,
}

/// Credential helper — resolves credentials for git operations.
pub struct CredentialHelper {
    backend: CredentialBackend,
    /// In-memory cache for the Cache backend.
    cache: std::collections::HashMap<String, (String, String)>,
}

impl CredentialHelper {
    /// Create from git config, auto-detecting the configured helper.
    pub fn from_config() -> Self {
        let backend = detect_backend();
        Self {
            backend,
            cache: std::collections::HashMap::new(),
        }
    }

    /// Create with a specific backend.
    pub fn with_backend(backend: CredentialBackend) -> Self {
        Self {
            backend,
            cache: std::collections::HashMap::new(),
        }
    }

    /// Get credentials for a URL. Returns (username, password).
    pub fn get(&self, url: &str, username: Option<&str>) -> Option<(String, String)> {
        match &self.backend {
            CredentialBackend::Cache => {
                self.cache.get(url).cloned()
            }
            CredentialBackend::Store => {
                let store = CredentialStore::default();
                if let Some(user) = username {
                    store.get_for_user(url, user).map(|pass| (user.to_string(), pass))
                } else {
                    store.get(url)
                }
            }
            CredentialBackend::External(helper) => {
                get_from_external(helper, url, username)
            }
        }
    }

    /// Store credentials for a URL.
    pub fn store(&mut self, url: &str, username: &str, password: &str) -> bool {
        match &self.backend {
            CredentialBackend::Cache => {
                self.cache.insert(url.to_string(), (username.to_string(), password.to_string()));
                true
            }
            CredentialBackend::Store => {
                CredentialStore::default().store(url, username, password).is_ok()
            }
            CredentialBackend::External(helper) => {
                store_to_external(helper, url, username, password)
            }
        }
    }

    /// List available credential helpers on this platform.
    pub fn available_helpers() -> Vec<HelperInfo> {
        let mut helpers = vec![
            HelperInfo {
                name: "cache".to_string(),
                description: "In-memory cache (credentials must be re-entered each session)".to_string(),
            },
            HelperInfo {
                name: "store".to_string(),
                description: "Store credentials unencrypted on disk (~/.git-credentials)".to_string(),
            },
        ];

        #[cfg(target_os = "macos")]
        helpers.push(HelperInfo {
            name: "osxkeychain".to_string(),
            description: "macOS Keychain".to_string(),
        });

        #[cfg(target_os = "windows")]
        helpers.push(HelperInfo {
            name: "wincred".to_string(),
            description: "Windows Credential Manager".to_string(),
        });

        #[cfg(target_os = "linux")]
        {
            // Check for libsecret
            if Command::new("git").args(["credential-libsecret", "get"]).output().is_ok() {
                helpers.push(HelperInfo {
                    name: "libsecret".to_string(),
                    description: "GNOME/Freedesktop Secret Service (libsecret)".to_string(),
                });
            }
        }

        helpers
    }
}

// Private helpers

/// Detect the configured credential backend from git config.
fn detect_backend() -> CredentialBackend {
    if let Ok(config) = git2::Config::open_default() {
        if let Ok(helper) = config.get_string("credential.helper") {
            return match helper.as_str() {
                "cache" | "" => CredentialBackend::Cache,
                "store" | "git-credential-store" => CredentialBackend::Store,
                other => CredentialBackend::External(other.to_string()),
            };
        }
    }
    CredentialBackend::Cache
}

/// Get credentials using an external helper (e.g. osxkeychain, libsecret).
fn get_from_external(helper: &str, url: &str, username: Option<&str>) -> Option<(String, String)> {
    let helper_cmd = if helper.contains('/') || helper.contains('\\') {
        helper.to_string()
    } else {
        format!("git-credential-{}", helper)
    };

    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.to_string()))?;
    let protocol = url::Url::parse(url).ok().map(|u| u.scheme().to_string()).unwrap_or_else(|| "https".to_string());

    let mut input = format!("protocol={}\nhost={}\n", protocol, host);
    if let Some(user) = username {
        input.push_str(&format!("username={}\n", user));
    }
    input.push('\n');

    let output = Command::new(&helper_cmd)
        .arg("get")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
        .and_then(|mut child| {
            use std::io::Write;
            if let Some(stdin) = child.stdin.as_mut() {
                let _ = stdin.write_all(input.as_bytes());
            }
            child.wait_with_output().ok()
        })?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut user = String::new();
    let mut pass = String::new();
    for line in stdout.lines() {
        if let Some(val) = line.strip_prefix("username=") {
            user = val.to_string();
        } else if let Some(val) = line.strip_prefix("password=") {
            pass = val.to_string();
        }
    }

    if !user.is_empty() && !pass.is_empty() {
        Some((user, pass))
    } else {
        None
    }
}

/// Store credentials using an external helper.
fn store_to_external(helper: &str, url: &str, username: &str, password: &str) -> bool {
    let helper_cmd = if helper.contains('/') || helper.contains('\\') {
        helper.to_string()
    } else {
        format!("git-credential-{}", helper)
    };

    let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(|h| h.to_string()));
    let protocol = url::Url::parse(url).ok().map(|u| u.scheme().to_string());

    let input = format!(
        "protocol={}\nhost={}\nusername={}\npassword={}\n\n",
        protocol.as_deref().unwrap_or("https"),
        host.as_deref().unwrap_or(""),
        username,
        password
    );

    Command::new(&helper_cmd)
        .arg("store")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
        .and_then(|mut child| {
            use std::io::Write;
            if let Some(stdin) = child.stdin.as_mut() {
                let _ = stdin.write_all(input.as_bytes());
            }
            child.wait().ok()
        })
        .map(|s| s.success())
        .unwrap_or(false)
}
