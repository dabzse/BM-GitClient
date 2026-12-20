// BM::GitClient — Credential Store
//
// Ported from src/cred/Store.h/.cpp
// Reads/writes ~/.git-credentials in the standard git-credential-store format.
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::io::{BufRead, Write};
use std::path::PathBuf;
use url::Url;

/// Reads and writes credentials in the git-credential-store format.
/// File format: one URL per line, e.g. https://user:pass@host.com
pub struct CredentialStore {
    path: PathBuf,
}

impl CredentialStore {
    /// Create a store pointing to the default ~/.git-credentials file.
    pub fn default_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".git-credentials")
    }

    /// Create with a specific path.
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Create with the default path.
    pub fn default() -> Self {
        Self::new(Self::default_path())
    }

    /// Look up credentials for a URL. Returns (username, password) if found.
    pub fn get(&self, url: &str) -> Option<(String, String)> {
        let target_host = extract_host(url)?;
        let target_scheme = extract_scheme(url);
        let entries = self.read_all();

        for (scheme, host, user, pass) in &entries {
            if host == &target_host && (scheme == &target_scheme || target_scheme.is_empty()) {
                return Some((user.clone(), pass.clone()));
            }
        }
        None
    }

    /// Look up credentials for a URL with a specific username.
    pub fn get_for_user(&self, url: &str, username: &str) -> Option<String> {
        let target_host = extract_host(url)?;
        let target_scheme = extract_scheme(url);
        let entries = self.read_all();

        for (scheme, host, user, pass) in &entries {
            if host == &target_host && user == username
                && (scheme == &target_scheme || target_scheme.is_empty())
            {
                return Some(pass.clone());
            }
        }
        None
    }

    /// Store credentials for a URL.
    pub fn store(&self, url: &str, username: &str, password: &str) -> std::io::Result<()> {
        let host = extract_host(url).unwrap_or_default();
        let scheme = extract_scheme(url);
        let scheme = if scheme.is_empty() { "https" } else { &scheme };

        // Read existing, filter out matching entry, add new
        let mut entries = self.read_all();
        entries.retain(|(s, h, u, _)| !(h == &host && u == username && s == scheme));
        entries.push((scheme.to_string(), host, username.to_string(), password.to_string()));

        self.write_all(&entries)
    }

    /// Remove credentials for a URL + username.
    pub fn remove(&self, url: &str, username: &str) -> std::io::Result<()> {
        let host = extract_host(url).unwrap_or_default();
        let mut entries = self.read_all();
        entries.retain(|(_, h, u, _)| !(h == &host && u == username));
        self.write_all(&entries)
    }

    // Private

    /// Read all entries from the credentials file.
    /// Returns Vec<(scheme, host, username, password)>.
    fn read_all(&self) -> Vec<(String, String, String, String)> {
        let file = match std::fs::File::open(&self.path) {
            Ok(f) => f,
            Err(_) => return Vec::new(),
        };
        let reader = std::io::BufReader::new(file);
        let mut entries = Vec::new();

        for line in reader.lines().flatten() {
            let line = line.trim().to_string();
            if line.is_empty() {
                continue;
            }
            // Decode percent-encoded URL
            if let Ok(parsed) = Url::parse(&line) {
                let scheme = parsed.scheme().to_string();
                let host = parsed.host_str().unwrap_or("").to_string();
                let user = parsed.username().to_string();
                let pass = parsed.password().unwrap_or("").to_string();
                if !host.is_empty() && !user.is_empty() {
                    entries.push((scheme, host, user, pass));
                }
            }
        }
        entries
    }

    /// Write all entries back to the credentials file.
    fn write_all(&self, entries: &[(String, String, String, String)]) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(&self.path)?;
        for (scheme, host, user, pass) in entries {
            writeln!(file, "{}://{}:{}@{}", scheme, user, pass, host)?;
        }
        // Set restrictive permissions on Unix
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

// URL helpers

fn extract_host(url: &str) -> Option<String> {
    // Try standard URL parsing first
    if let Ok(parsed) = Url::parse(url) {
        if let Some(host) = parsed.host_str() {
            return Some(host.to_string());
        }
    }
    // Try SSH-style: git@host:path
    if let Some(at_pos) = url.find('@') {
        let rest = &url[at_pos + 1..];
        if let Some(colon_pos) = rest.find(':') {
            return Some(rest[..colon_pos].to_string());
        }
    }
    None
}

fn extract_scheme(url: &str) -> String {
    if let Ok(parsed) = Url::parse(url) {
        return parsed.scheme().to_string();
    }
    if url.contains("@") && url.contains(":") && !url.contains("://") {
        return "ssh".to_string();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_get_overwrite_and_remove_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "bm_git_cred_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let cred_path = dir.join("creds");
        let _ = std::fs::remove_file(&cred_path);

        let store = CredentialStore::new(cred_path.clone());
        assert!(store.get("https://github.com/user/repo.git").is_none());

        store
            .store("https://github.com/user/repo.git", "alice", "secret1")
            .unwrap();
        assert_eq!(
            store.get("https://github.com/other/repo.git"),
            Some(("alice".to_string(), "secret1".to_string()))
        );
        assert_eq!(
            store.get_for_user("https://github.com/other/repo.git", "alice"),
            Some("secret1".to_string())
        );

        // Overwrite password for same host/user
        store
            .store("https://github.com/user/repo.git", "alice", "secret2")
            .unwrap();
        assert_eq!(
            store.get_for_user("https://github.com/user/repo.git", "alice"),
            Some("secret2".to_string())
        );

        store.remove("https://github.com/user/repo.git", "alice").unwrap();
        assert!(store.get("https://github.com/user/repo.git").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
