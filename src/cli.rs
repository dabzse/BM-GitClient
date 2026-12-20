// BM::GitClient — CLI installer
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::Path;

pub fn install_cli() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        let target = std::path::PathBuf::from("/usr/local/bin/bm-git-client");
        if target.exists() { std::fs::remove_file(&target).map_err(|e| e.to_string())?; }
        std::os::unix::fs::symlink(&exe, &target).map_err(|e| format!("Symlink failed: {}", e))?;
    }
    Ok(())
}

pub fn is_cli_installed() -> bool {
    #[cfg(unix)]
    { Path::new("/usr/local/bin/bm-git-client").exists() }
    #[cfg(not(unix))]
    { false }
}
