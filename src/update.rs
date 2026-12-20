// BM::GitClient — Auto-updater
// SPDX-License-Identifier: AGPL-3.0-or-later

use serde::Deserialize;

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    UpToDate,
    Available { version: String, changelog: String, download_url: String },
    Error(String),
}

#[derive(Debug, Deserialize)]
struct GithubRelease { tag_name: String, body: Option<String>, assets: Vec<GithubAsset> }

#[derive(Debug, Deserialize)]
struct GithubAsset { name: String, browser_download_url: String }

pub async fn check_updates(current_version: &str, repo_slug: &str) -> UpdateStatus {
    let url = format!("https://api.github.com/repos/{}/releases/latest", repo_slug);
    let client = match reqwest::Client::builder().user_agent("BM-GitClient").build() {
        Ok(c) => c, Err(e) => return UpdateStatus::Error(e.to_string()),
    };
    let response = match client.get(&url).send().await {
        Ok(r) => r, Err(e) => return UpdateStatus::Error(e.to_string()),
    };
    let release: GithubRelease = match response.json().await {
        Ok(r) => r, Err(e) => return UpdateStatus::Error(e.to_string()),
    };
    let remote = release.tag_name.trim_start_matches('v');
    if remote <= current_version { return UpdateStatus::UpToDate; }
    let platform = if cfg!(target_os = "linux") { "linux" } else if cfg!(target_os = "macos") { "macos" }
        else if cfg!(target_os = "windows") { "windows" } else { "unknown" };
    let download_url = release.assets.iter()
        .find(|a| a.name.to_lowercase().contains(platform))
        .map(|a| a.browser_download_url.clone()).unwrap_or_default();
    UpdateStatus::Available { version: remote.to_string(), changelog: release.body.unwrap_or_default(), download_url }
}
