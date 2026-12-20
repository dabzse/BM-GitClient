// BM::GitClient — Portable configuration directory & cross-machine path codec
//
// Enables side-by-side binary config storage (`--portable`, `bm-git-client.portable`,
// `BM_GIT_CLIENT_CONFIG_DIR`) and encodes/decodes portable `~/` and `${PORTABLE_ROOT}/` paths.
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const APP_DIR_NAME: &str = "bm-git-client";
pub const PORTABLE_MARKER_FILE: &str = "bm-git-client.portable";
pub const PORTABLE_DATA_DIR: &str = "bm-git-client-data";
const PORTABLE_ROOT_TOKEN: &str = "${PORTABLE_ROOT}";
const CONFIG_DIR_ENV: &str = "BM_GIT_CLIENT_CONFIG_DIR";

#[derive(Debug, Clone)]
pub struct ConfigLocation {
    pub config_dir: PathBuf,
    pub portable_root: Option<PathBuf>,
    pub is_portable: bool,
}

static CONFIG_LOCATION: OnceLock<ConfigLocation> = OnceLock::new();

/// Initialize global config directory settings at application startup.
pub fn init_config_location(portable_flag: bool, explicit_dir: Option<&Path>) -> &'static ConfigLocation {
    CONFIG_LOCATION.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        let env_dir = std::env::var_os(CONFIG_DIR_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let os_default = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(APP_DIR_NAME);

        resolve_config_location_with(
            portable_flag,
            explicit_dir,
            env_dir.as_deref(),
            exe_dir.as_deref(),
            &os_default,
        )
    })
}

/// Pure resolver extracted for unit testing.
pub fn resolve_config_location_with(
    portable_flag: bool,
    explicit_dir: Option<&Path>,
    env_dir: Option<&Path>,
    exe_dir: Option<&Path>,
    os_default: &Path,
) -> ConfigLocation {
    if let Some(dir) = explicit_dir {
        let abs = make_abs(dir);
        return ConfigLocation {
            portable_root: abs.parent().map(Path::to_path_buf),
            config_dir: abs,
            is_portable: true,
        };
    }

    if portable_flag {
        if let Some(exe) = exe_dir {
            let root = canon_best_effort(exe);
            return ConfigLocation {
                config_dir: root.join(PORTABLE_DATA_DIR),
                portable_root: Some(root),
                is_portable: true,
            };
        }
    }

    if let Some(dir) = env_dir {
        let abs = make_abs(dir);
        return ConfigLocation {
            portable_root: abs.parent().map(Path::to_path_buf),
            config_dir: abs,
            is_portable: true,
        };
    }

    if let Some(exe) = exe_dir {
        let marker = exe.join(PORTABLE_MARKER_FILE);
        let data_dir = exe.join(PORTABLE_DATA_DIR);
        if marker.exists() || data_dir.is_dir() {
            let root = canon_best_effort(exe);
            return ConfigLocation {
                config_dir: root.join(PORTABLE_DATA_DIR),
                portable_root: Some(root),
                is_portable: true,
            };
        }
    }

    ConfigLocation {
        config_dir: os_default.to_path_buf(),
        portable_root: None,
        is_portable: false,
    }
}

/// Active configuration location (falls back to env/portable detection if not explicitly initialized).
pub fn active_location() -> &'static ConfigLocation {
    init_config_location(false, None)
}

/// Active directory where `settings.json`, `workspaces.json`, and `recent.json` live.
pub fn config_dir() -> PathBuf {
    active_location().config_dir.clone()
}

/// Directory alongside the running executable (when known).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(canon_best_effort))
}

/// Encode an absolute filesystem path into a portable JSON representation:
/// 1. `${PORTABLE_ROOT}/...` if inside `portable_root`
/// 2. `~/...` if inside `home_dir`
/// 3. Forward-slash normalized path otherwise.
pub fn encode_path_with(
    raw: &str,
    portable_root: Option<&Path>,
    home_dir: Option<&Path>,
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with(PORTABLE_ROOT_TOKEN) || trimmed.starts_with("~/") || trimmed == "~" {
        return trimmed.replace('\\', "/");
    }

    let abs = canon_best_effort(Path::new(trimmed));
    if let Some(root) = portable_root {
        let root_c = canon_best_effort(root);
        if let Ok(rel) = abs.strip_prefix(&root_c) {
            let rel_str = path_to_slash(rel);
            return if rel_str.is_empty() {
                PORTABLE_ROOT_TOKEN.to_string()
            } else {
                format!("{PORTABLE_ROOT_TOKEN}/{rel_str}")
            };
        }
    }

    if let Some(home) = home_dir {
        let home_c = canon_best_effort(home);
        if let Ok(rel) = abs.strip_prefix(&home_c) {
            let rel_str = path_to_slash(rel);
            return if rel_str.is_empty() {
                "~".to_string()
            } else {
                format!("~/{rel_str}")
            };
        }
    }

    path_to_slash(&abs)
}

/// Decode a stored portable path string back into a local native path string.
pub fn decode_path_with(
    stored: &str,
    portable_root: Option<&Path>,
    home_dir: Option<&Path>,
) -> String {
    let trimmed = stored.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let normalized = trimmed.replace('\\', "/");

    let resolved: PathBuf = if normalized == PORTABLE_ROOT_TOKEN {
        portable_root
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(trimmed))
    } else if let Some(rest) = normalized.strip_prefix(&format!("{PORTABLE_ROOT_TOKEN}/")) {
        match portable_root {
            Some(root) => join_slash_segments(root, rest),
            None => PathBuf::from(trimmed),
        }
    } else if normalized == "~" {
        home_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(trimmed))
    } else if let Some(rest) = normalized.strip_prefix("~/") {
        match home_dir {
            Some(home) => join_slash_segments(home, rest),
            None => PathBuf::from(trimmed),
        }
    } else {
        PathBuf::from(trimmed)
    };

    canon_best_effort(&resolved).to_string_lossy().into_owned()
}

/// Convenience encoder using active runtime portable root and `$HOME`.
pub fn encode_path(raw: &str) -> String {
    let loc = active_location();
    let home = dirs::home_dir();
    encode_path_with(raw, loc.portable_root.as_deref(), home.as_deref())
}

/// Convenience decoder using active runtime portable root and `$HOME`.
pub fn decode_path(stored: &str) -> String {
    let loc = active_location();
    let home = dirs::home_dir();
    decode_path_with(stored, loc.portable_root.as_deref(), home.as_deref())
}

/// Create `bm-git-client.portable` + `bm-git-client-data/` next to the running executable
/// and copy current config files (`settings.json`, `workspaces.json`, `recent.json`) into it
/// if missing there. Takes effect on next launch (or immediately for freshly saved files).
pub fn initialize_portable_folder_beside_exe() -> Result<PathBuf, String> {
    let exe = exe_dir().ok_or_else(|| "Could not determine executable directory".to_string())?;
    let data_dir = exe.join(PORTABLE_DATA_DIR);
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("Failed to create {}: {}", data_dir.display(), e))?;
    let marker = exe.join(PORTABLE_MARKER_FILE);
    if !marker.exists() {
        std::fs::write(
            &marker,
            "Presence of this file enables BM::GitClient portable config beside the binary.\n",
        )
        .map_err(|e| format!("Failed to write {}: {}", marker.display(), e))?;
    }

    let current_dir = config_dir();
    if canon_best_effort(&current_dir) != canon_best_effort(&data_dir) {
        for filename in [
            "settings.json",
            "workspaces.json",
            "recent.json",
            "accounts.json",
            "host_tokens.json",
        ] {
            let src = current_dir.join(filename);
            let dst = data_dir.join(filename);
            if src.exists() && !dst.exists() {
                if std::fs::copy(&src, &dst).is_ok() && filename == "host_tokens.json" {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o600));
                    }
                }
            }
        }
    }

    Ok(data_dir)
}

fn strip_windows_verbatim(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{}", rest));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p
}

fn canon_best_effort(p: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(p) {
        return strip_windows_verbatim(canon);
    }
    let mut tail = Vec::new();
    let mut cur = p;
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return strip_windows_verbatim(p.to_path_buf());
        };
        tail.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return strip_windows_verbatim(p.to_path_buf());
        };
        cur = parent;
    }
    let mut out = std::fs::canonicalize(cur)
        .map(strip_windows_verbatim)
        .unwrap_or_else(|_| strip_windows_verbatim(cur.to_path_buf()));
    for seg in tail.into_iter().rev() {
        out.push(seg);
    }
    out
}

fn make_abs(p: &Path) -> PathBuf {
    if p.is_absolute() {
        canon_best_effort(p)
    } else if let Ok(cwd) = std::env::current_dir() {
        canon_best_effort(&cwd.join(p))
    } else {
        p.to_path_buf()
    }
}

fn path_to_slash(p: &Path) -> String {
    use std::path::Component;
    let mut out = String::new();
    for comp in p.components() {
        match comp {
            Component::Prefix(pre) => out.push_str(&pre.as_os_str().to_string_lossy()),
            Component::RootDir => {
                if !out.ends_with('/') {
                    out.push('/');
                }
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str("..");
            }
            Component::Normal(seg) => {
                if !out.is_empty() && !out.ends_with('/') {
                    out.push('/');
                }
                out.push_str(&seg.to_string_lossy());
            }
        }
    }
    out
}

fn join_slash_segments(base: &Path, rel_slash: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for seg in rel_slash.split('/').filter(|s| !s.is_empty() && *s != ".") {
        out.push(seg);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDirGuard(PathBuf);
    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_client_portable_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn encodes_and_decodes_portable_root_and_home_paths() {
        let tmp = TempDirGuard::new("codec");
        let usb_a = tmp.0.join("usb_mount_linux");
        let usb_b = tmp.0.join("usb_mount_other_pc");
        let repo_a = usb_a.join("repos/my-app");
        let repo_b = usb_b.join("repos/my-app");
        std::fs::create_dir_all(&repo_a).unwrap();
        std::fs::create_dir_all(&repo_b).unwrap();

        let home_a = tmp.0.join("home_alice");
        let home_b = tmp.0.join("home_bob");
        let proj_a = home_a.join("code/widget");
        let proj_b = home_b.join("code/widget");
        std::fs::create_dir_all(&proj_a).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();

        // Encoded under Alice's mount / home:
        let enc_usb = encode_path_with(
            &repo_a.to_string_lossy(),
            Some(&usb_a),
            Some(&home_a),
        );
        assert_eq!(enc_usb, "${PORTABLE_ROOT}/repos/my-app");

        let enc_home = encode_path_with(
            &proj_a.to_string_lossy(),
            Some(&usb_a),
            Some(&home_a),
        );
        assert_eq!(enc_home, "~/code/widget");

        // Decoded on another machine/user:
        let dec_usb = decode_path_with(&enc_usb, Some(&usb_b), Some(&home_b));
        assert_eq!(PathBuf::from(dec_usb), canon_best_effort(&repo_b));

        let dec_home = decode_path_with(&enc_home, Some(&usb_b), Some(&home_b));
        assert_eq!(PathBuf::from(dec_home), canon_best_effort(&proj_b));

        // External absolute paths keep a clean single leading slash / drive prefix.
        #[cfg(windows)]
        let (ext_in, ext_expected) = (r"Z:\opt\repos\external", "Z:/opt/repos/external");
        #[cfg(not(windows))]
        let (ext_in, ext_expected) = ("/opt/repos/external", "/opt/repos/external");
        assert_eq!(
            encode_path_with(ext_in, Some(&usb_a), Some(&home_a)),
            ext_expected
        );
    }

    #[test]
    fn detects_portable_marker_beside_executable() {
        let tmp = TempDirGuard::new("marker");
        let exe_dir = tmp.0.join("bin");
        std::fs::create_dir_all(&exe_dir).unwrap();
        let os_def = tmp.0.join("os_cfg");

        let loc_default = resolve_config_location_with(false, None, None, Some(&exe_dir), &os_def);
        assert!(!loc_default.is_portable);
        assert_eq!(loc_default.config_dir, os_def);

        // Creating marker activates portable folder next to exe.
        std::fs::write(exe_dir.join(PORTABLE_MARKER_FILE), "").unwrap();
        let loc_marker = resolve_config_location_with(false, None, None, Some(&exe_dir), &os_def);
        assert!(loc_marker.is_portable);
        assert_eq!(
            loc_marker.config_dir,
            canon_best_effort(&exe_dir).join(PORTABLE_DATA_DIR)
        );
    }
}
