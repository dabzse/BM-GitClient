// BM::GitClient — SSH Key Management module
//
// Discovers, generates, and manages SSH keys for git authentication.
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::{Path, PathBuf};
use std::process::Command;

/// Information about an SSH key pair.
#[derive(Debug, Clone)]
pub struct SshKeyInfo {
    /// The name/filename of the key (e.g. "id_ed25519").
    pub name: String,
    /// Full path to the private key.
    pub private_key_path: PathBuf,
    /// Full path to the public key.
    pub public_key_path: PathBuf,
    /// The key type (e.g. "ed25519", "rsa", "ecdsa").
    pub key_type: SshKeyType,
    /// Public key fingerprint (SHA256).
    pub fingerprint: Option<String>,
    /// The public key content.
    pub public_key_content: Option<String>,
    /// Comment from the public key.
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshKeyType {
    Ed25519,
    Rsa,
    Ecdsa,
    Dsa,
    Unknown,
}

impl SshKeyType {
    pub fn from_name(name: &str) -> Self {
        if name.contains("ed25519") { Self::Ed25519 }
        else if name.contains("ecdsa") { Self::Ecdsa }
        else if name.contains("dsa") && !name.contains("ecdsa") { Self::Dsa }
        else if name.contains("rsa") { Self::Rsa }
        else { Self::Unknown }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Ed25519 => "ED25519",
            Self::Rsa => "RSA",
            Self::Ecdsa => "ECDSA",
            Self::Dsa => "DSA",
            Self::Unknown => "Unknown",
        }
    }

    pub fn keygen_flag(&self) -> &'static str {
        match self {
            Self::Ed25519 => "ed25519",
            Self::Rsa => "rsa",
            Self::Ecdsa => "ecdsa",
            Self::Dsa => "dsa",
            Self::Unknown => "ed25519",
        }
    }
}

/// Get the SSH directory (usually ~/.ssh).
pub fn ssh_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh"))
}

/// Discover all SSH keys in the default SSH directory.
pub fn discover_keys() -> Vec<SshKeyInfo> {
    let ssh_dir = match ssh_dir() {
        Some(d) if d.exists() => d,
        _ => return Vec::new(),
    };

    let mut keys = Vec::new();
    let known_private_names = [
        "id_ed25519", "id_rsa", "id_ecdsa", "id_dsa", "id_ed25519_sk", "id_ecdsa_sk",
    ];

    // Check standard key filenames
    for name in &known_private_names {
        let private_path = ssh_dir.join(name);
        let public_path = ssh_dir.join(format!("{}.pub", name));
        if private_path.exists() {
            let key_type = SshKeyType::from_name(name);
            let (fingerprint, public_content, comment) = if public_path.exists() {
                read_public_key_info(&public_path)
            } else {
                (None, None, None)
            };

            keys.push(SshKeyInfo {
                name: name.to_string(),
                private_key_path: private_path,
                public_key_path: public_path,
                key_type,
                fingerprint,
                public_key_content: public_content,
                comment,
            });
        }
    }

    // Also scan for any non-standard key files
    if let Ok(entries) = std::fs::read_dir(&ssh_dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().map(|e| e == "pub").unwrap_or(false) {
                let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                if !known_private_names.contains(&stem) {
                    let private_path = ssh_dir.join(stem);
                    if private_path.exists() {
                        let key_type = SshKeyType::from_name(stem);
                        let (fingerprint, public_content, comment) = read_public_key_info(&path);
                        keys.push(SshKeyInfo {
                            name: stem.to_string(),
                            private_key_path: private_path,
                            public_key_path: path.clone(),
                            key_type,
                            fingerprint,
                            public_key_content: public_content,
                            comment,
                        });
                    }
                }
            }
        }
    }

    keys
}

/// Read public key info (fingerprint, content, comment).
fn read_public_key_info(pub_path: &Path) -> (Option<String>, Option<String>, Option<String>) {
    let content = match std::fs::read_to_string(pub_path) {
        Ok(c) => c,
        Err(_) => return (None, None, None),
    };

    let content_trimmed = content.trim().to_string();

    // Parse comment from public key (last field after type and key data)
    let comment = content_trimmed.splitn(3, ' ').nth(2).map(|c| c.to_string());

    // Get fingerprint via ssh-keygen
    let fingerprint = Command::new("ssh-keygen")
        .args(["-l", "-f", &pub_path.to_string_lossy()])
        .output()
        .ok()
        .and_then(|out| {
            if out.status.success() {
                String::from_utf8(out.stdout).ok().map(|s| s.trim().to_string())
            } else {
                None
            }
        });

    (fingerprint, Some(content_trimmed), comment)
}

/// Generate a new SSH key pair.
pub fn generate_key(
    key_type: SshKeyType,
    comment: &str,
    filename: &str,
    passphrase: &str,
) -> std::result::Result<SshKeyInfo, String> {
    let ssh_dir = ssh_dir().ok_or("Could not find SSH directory")?;
    std::fs::create_dir_all(&ssh_dir).map_err(|e| e.to_string())?;

    let private_path = ssh_dir.join(filename);
    let public_path = ssh_dir.join(format!("{}.pub", filename));

    if private_path.exists() {
        return Err(format!("Key file '{}' already exists", filename));
    }

    let mut args = vec![
        "-t".to_string(), key_type.keygen_flag().to_string(),
        "-C".to_string(), comment.to_string(),
        "-f".to_string(), private_path.to_string_lossy().to_string(),
        "-N".to_string(), passphrase.to_string(),
    ];

    // For RSA, default to 4096 bits
    if key_type == SshKeyType::Rsa {
        args.extend(["-b".to_string(), "4096".to_string()]);
    }

    let output = Command::new("ssh-keygen")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to run ssh-keygen: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ssh-keygen failed: {}", stderr));
    }

    let (fingerprint, public_content, key_comment) = read_public_key_info(&public_path);

    Ok(SshKeyInfo {
        name: filename.to_string(),
        private_key_path: private_path,
        public_key_path: public_path,
        key_type,
        fingerprint,
        public_key_content: public_content,
        comment: key_comment,
    })
}

/// Check if an SSH agent is running and list loaded keys.
pub fn agent_list_keys() -> Vec<String> {
    Command::new("ssh-add")
        .arg("-l")
        .output()
        .ok()
        .and_then(|out| {
            if out.status.success() {
                String::from_utf8(out.stdout).ok().map(|s| {
                    s.lines().map(|l| l.to_string()).collect()
                })
            } else {
                None
            }
        })
        .unwrap_or_default()
}

/// Add a key to the SSH agent.
pub fn agent_add_key(private_key_path: &Path) -> std::result::Result<(), String> {
    let output = Command::new("ssh-add")
        .arg(private_key_path)
        .output()
        .map_err(|e| format!("Failed to run ssh-add: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

/// Remove a key from the SSH agent.
pub fn agent_remove_key(private_key_path: &Path) -> std::result::Result<(), String> {
    let output = Command::new("ssh-add")
        .args(["-d", &private_key_path.to_string_lossy()])
        .output()
        .map_err(|e| format!("Failed to run ssh-add: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}
