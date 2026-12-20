// BM::GitClient — Git Config wrapper
//
// Wraps git2::Config, ported from src/git/Config.h/.cpp
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::error::Result;
use std::path::{Path, PathBuf};

/// Wrapper around git2::Config providing typed access to git configuration.
pub struct Config {
    inner: git2::Config,
}

impl Config {
    /// Create from a git2 config.
    pub fn from_git2(config: git2::Config) -> Self {
        Self { inner: config }
    }

    /// Open the global git config.
    pub fn global() -> Result<Self> {
        let config = git2::Config::open_default()?;
        Ok(Self { inner: config })
    }

    /// Get a string value from config.
    pub fn string(&self, key: &str) -> Option<String> {
        self.inner.get_string(key).ok()
    }

    /// Get a boolean value from config.
    pub fn bool(&self, key: &str) -> Option<bool> {
        self.inner.get_bool(key).ok()
    }

    /// Get a boolean value with a default.
    pub fn bool_or(&self, key: &str, default: bool) -> bool {
        self.inner.get_bool(key).unwrap_or(default)
    }

    /// Get an integer value from config.
    pub fn int(&self, key: &str) -> Option<i64> {
        self.inner.get_i64(key).ok()
    }

    /// Get an integer value with a default.
    pub fn int_or(&self, key: &str, default: i64) -> i64 {
        self.inner.get_i64(key).unwrap_or(default)
    }

    /// Get a string value with a default.
    pub fn string_or(&self, key: &str, default: &str) -> String {
        self.inner
            .get_string(key)
            .unwrap_or_else(|_| default.to_string())
    }

    /// Set a string value.
    pub fn set_string(&mut self, key: &str, value: &str) -> Result<()> {
        self.inner.set_str(key, value)?;
        Ok(())
    }

    /// Set a boolean value.
    pub fn set_bool(&mut self, key: &str, value: bool) -> Result<()> {
        self.inner.set_bool(key, value)?;
        Ok(())
    }

    /// Set an integer value.
    pub fn set_int(&mut self, key: &str, value: i64) -> Result<()> {
        self.inner.set_i64(key, value)?;
        Ok(())
    }

    /// Remove a config entry.
    pub fn remove(&mut self, key: &str) -> Result<()> {
        self.inner.remove(key)?;
        Ok(())
    }

    /// Check if the config is valid (has at least one entry).
    pub fn is_valid(&self) -> bool {
        // Try to iterate; if we can get at least one entry, it's valid
        self.inner.get_string("user.name").is_ok()
            || self.inner.get_string("user.email").is_ok()
            || self.inner.entries(None).is_ok()
    }

    /// Get a reference to the inner git2 config.
    pub fn inner(&self) -> &git2::Config {
        &self.inner
    }

    /// Get the path for the app-specific config directory.
    pub fn app_config_dir(git_dir: &Path) -> PathBuf {
        git_dir.join("bm-git-client")
    }

    /// Get the app-specific config file path.
    pub fn app_config_path(git_dir: &Path) -> PathBuf {
        Self::app_config_dir(git_dir).join("config")
    }
}

/// Editable snapshot of user & repository Git configuration shown in Settings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitConfigProfile {
    pub user_name: String,
    pub user_email: String,
    pub default_branch: String,
    pub pull_rebase: bool,
    pub signing_key: String,
    pub gpg_sign: bool,
    pub local_user_name: String,
    pub local_user_email: String,
}

impl GitConfigProfile {
    /// Returns `true` when global `user.name` and `user.email` are both configured.
    pub fn is_identity_configured(&self) -> bool {
        !self.user_name.trim().is_empty() && !self.user_email.trim().is_empty()
    }
}

fn read_str(cfg: &git2::Config, key: &str) -> String {
    cfg.get_string(key).unwrap_or_default()
}

fn read_bool(cfg: &git2::Config, key: &str) -> bool {
    cfg.get_bool(key).unwrap_or(false)
}

fn write_optional_str(cfg: &mut git2::Config, key: &str, value: &str) -> Result<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        let _ = cfg.remove(key);
    } else {
        cfg.set_str(key, trimmed)?;
    }
    Ok(())
}

/// Read profile values from explicit global and optional local `git2::Config` handles.
pub fn load_profile_from_configs(
    global_cfg: Option<&git2::Config>,
    local_cfg: Option<&git2::Config>,
) -> GitConfigProfile {
    let mut profile = GitConfigProfile::default();
    if let Some(cfg) = global_cfg {
        profile.user_name = read_str(cfg, "user.name");
        profile.user_email = read_str(cfg, "user.email");
        profile.default_branch = read_str(cfg, "init.defaultBranch");
        profile.pull_rebase = read_bool(cfg, "pull.rebase");
        profile.signing_key = read_str(cfg, "user.signingkey");
        profile.gpg_sign = read_bool(cfg, "commit.gpgsign");
    }
    if let Some(cfg) = local_cfg {
        profile.local_user_name = read_str(cfg, "user.name");
        profile.local_user_email = read_str(cfg, "user.email");
    }
    profile
}

/// Persist profile values into global and optional local `git2::Config` handles.
pub fn save_profile_to_configs(
    profile: &GitConfigProfile,
    global_cfg: &mut git2::Config,
    local_cfg: Option<&mut git2::Config>,
) -> Result<()> {
    write_optional_str(global_cfg, "user.name", &profile.user_name)?;
    write_optional_str(global_cfg, "user.email", &profile.user_email)?;
    write_optional_str(global_cfg, "init.defaultBranch", &profile.default_branch)?;
    global_cfg.set_bool("pull.rebase", profile.pull_rebase)?;
    write_optional_str(global_cfg, "user.signingkey", &profile.signing_key)?;
    global_cfg.set_bool("commit.gpgsign", profile.gpg_sign)?;

    if let Some(cfg) = local_cfg {
        write_optional_str(cfg, "user.name", &profile.local_user_name)?;
        write_optional_str(cfg, "user.email", &profile.local_user_email)?;
    }
    Ok(())
}

/// Load the user's global `~/.gitconfig` and optional local `.git/config` for `repo_path`.
pub fn load_profile(repo_path: Option<&Path>) -> GitConfigProfile {
    let global_cfg = git2::Config::find_global()
        .ok()
        .and_then(|p| git2::Config::open(&p).ok());
    let local_cfg = repo_path
        .and_then(|p| git2::Repository::open(p).ok())
        .and_then(|r| r.config().ok())
        .and_then(|c| c.open_level(git2::ConfigLevel::Local).ok());
    load_profile_from_configs(global_cfg.as_ref(), local_cfg.as_ref())
}

/// Save global `~/.gitconfig` and optional local `.git/config` for `repo_path`.
pub fn save_profile(profile: &GitConfigProfile, repo_path: Option<&Path>) -> Result<()> {
    let global_path = git2::Config::find_global().unwrap_or_else(|_| {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".gitconfig")
    });
    let mut global_cfg = git2::Config::open(&global_path)?;
    let mut local_cfg = repo_path
        .and_then(|p| git2::Repository::open(p).ok())
        .and_then(|r| r.config().ok())
        .and_then(|c| c.open_level(git2::ConfigLevel::Local).ok());
    save_profile_to_configs(profile, &mut global_cfg, local_cfg.as_mut())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_config_profile_round_trip_on_temp_files() {
        let base = std::env::temp_dir().join(format!(
            "bm_git_cfg_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let global_path = base.join("global.gitconfig");
        let local_path = base.join("local.gitconfig");

        let mut g = git2::Config::open(&global_path).unwrap();
        let mut l = git2::Config::open(&local_path).unwrap();

        let profile = GitConfigProfile {
            user_name: "Alice Dev".to_string(),
            user_email: "alice@example.com".to_string(),
            default_branch: "main".to_string(),
            pull_rebase: true,
            signing_key: "ssh-ed25519 AAAA".to_string(),
            gpg_sign: false,
            local_user_name: "Work Alice".to_string(),
            local_user_email: String::new(),
        };

        save_profile_to_configs(&profile, &mut g, Some(&mut l)).unwrap();
        let g_read = git2::Config::open(&global_path).unwrap();
        let l_read = git2::Config::open(&local_path).unwrap();
        let loaded = load_profile_from_configs(Some(&g_read), Some(&l_read));
        assert_eq!(loaded, profile);
        let _ = std::fs::remove_dir_all(&base);
    }
}
