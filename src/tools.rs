// BM::GitClient — External tools
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind { Show, Edit, Diff, Merge }

#[derive(Debug, Clone)]
pub struct ToolInfo {
    pub name: String,
    pub command: String,
    pub arguments: String,
    pub found: bool,
}

impl ToolInfo {
    pub fn detect(name: &str, command: &str, arguments: &str) -> Self {
        let found = std::process::Command::new("which")
            .arg(command)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        Self { name: name.to_string(), command: command.to_string(), arguments: arguments.to_string(), found }
    }
}

pub fn builtin_diff_tools() -> Vec<ToolInfo> {
    vec![
        ToolInfo::detect("Meld", "meld", "$LOCAL $REMOTE"),
        ToolInfo::detect("KDiff3", "kdiff3", "$LOCAL $REMOTE"),
        ToolInfo::detect("VS Code", "code", "--diff $LOCAL $REMOTE"),
    ]
}

pub fn builtin_merge_tools() -> Vec<ToolInfo> {
    vec![
        ToolInfo::detect("Meld", "meld", "$LOCAL $BASE $REMOTE --output $MERGED"),
        ToolInfo::detect("KDiff3", "kdiff3", "$LOCAL $BASE $REMOTE -o $MERGED"),
        ToolInfo::detect("VS Code", "code", "--merge $LOCAL $REMOTE $BASE $MERGED"),
    ]
}

pub fn launch_diff(tool: &ToolInfo, local: &str, remote: &str) -> std::io::Result<std::process::Child> {
    let args_str = tool.arguments.replace("$LOCAL", local).replace("$REMOTE", remote);
    let args: Vec<&str> = args_str.split_whitespace().collect();
    Command::new(&tool.command).args(&args).spawn()
}
