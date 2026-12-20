// BM::GitClient — Confirmation dialog for prompts and destructive actions
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::patch::Hunk;
use git2::Oid;
use std::collections::BTreeSet;

/// Action pending user confirmation.
#[derive(Clone, Debug)]
pub enum PendingConfirmAction {
    DiscardFiles {
        paths: Vec<String>,
        remove_untracked: bool,
    },
    DiscardHunk {
        path: String,
        hunk: Hunk,
    },
    DiscardLines {
        path: String,
        hunk: Hunk,
        selected: BTreeSet<usize>,
    },
    StageLargeFiles(Vec<String>, u64),
    ResetHard(Oid),
    StashDrop(usize),
    DeleteRemote(String),
    MergeBranch {
        name: String,
        ff_only: bool,
        no_ff: bool,
    },
    RevertCommit(Oid),
    CherryPickCommit(Oid),
    ForcePushWithLease {
        remote: String,
    },
}

/// Modal confirmation dialog for destructive or prompt-configured operations.
#[derive(Default)]
pub struct ConfirmDialog {
    pub pending: Option<PendingConfirmAction>,
}

impl ConfirmDialog {
    pub fn open_with(&mut self, action: PendingConfirmAction) {
        self.pending = Some(action);
    }

    /// Render the confirmation dialog; returns the confirmed action if accepted.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<PendingConfirmAction> {
        let action = self.pending.clone()?;

        if super::close_on_escape(ctx) {
            self.pending = None;
            return None;
        }

        let (title, summary, detail, confirm_label, is_destructive) = match &action {
            PendingConfirmAction::DiscardFiles {
                paths,
                remove_untracked,
            } => {
                let target = if paths.len() == 1 {
                    format!("'{}'", paths[0])
                } else {
                    format!("{} file(s)", paths.len())
                };
                let msg = if *remove_untracked {
                    format!("Permanently delete untracked file {}?", target)
                } else {
                    format!("Discard uncommitted changes in {}?", target)
                };
                (
                    "Confirm Discard",
                    msg,
                    "This action cannot be undone.".to_string(),
                    "Discard",
                    true,
                )
            }
            PendingConfirmAction::DiscardHunk { path, hunk } => (
                "Confirm Discard Hunk",
                format!("Discard hunk {} in '{}'?", hunk.header.trim(), path),
                "Unstaged changes in this hunk will be permanently lost.".to_string(),
                "Discard Hunk",
                true,
            ),
            PendingConfirmAction::DiscardLines {
                path,
                selected,
                ..
            } => (
                "Confirm Discard Lines",
                format!("Discard {} selected line(s) in '{}'?", selected.len(), path),
                "Unstaged changes on these lines will be permanently lost.".to_string(),
                "Discard Lines",
                true,
            ),
            PendingConfirmAction::StageLargeFiles(paths, max_bytes) => {
                let mb = *max_bytes as f64 / (1024.0 * 1024.0);
                (
                    "Stage Large File",
                    format!(
                        "About to stage {} file(s) up to {:.1} MiB.",
                        paths.len(),
                        mb
                    ),
                    "Staging large binaries can bloat repository history.".to_string(),
                    "Stage Anyway",
                    false,
                )
            }
            PendingConfirmAction::ResetHard(oid) => {
                let s = oid.to_string();
                (
                    "Confirm Hard Reset",
                    format!(
                        "Reset current branch (--hard) to {}?",
                        &s[..7.min(s.len())]
                    ),
                    "All uncommitted staged and working-tree changes will be permanently discarded."
                        .to_string(),
                    "Reset Hard",
                    true,
                )
            }
            PendingConfirmAction::StashDrop(idx) => (
                "Confirm Drop Stash",
                format!("Permanently drop stash@{{{}}}?", idx),
                "This stash entry cannot be recovered after dropping.".to_string(),
                "Drop Stash",
                true,
            ),
            PendingConfirmAction::DeleteRemote(name) => (
                "Confirm Delete Remote",
                format!("Remove remote '{}' from this repository?", name),
                "Remote tracking configuration for this remote will be removed.".to_string(),
                "Delete Remote",
                true,
            ),
            PendingConfirmAction::MergeBranch { name, .. } => (
                "Confirm Merge",
                format!("Merge branch '{}' into the current branch?", name),
                String::new(),
                "Merge",
                false,
            ),
            PendingConfirmAction::ForcePushWithLease { remote } => (
                "Confirm Force Push",
                format!("Force-push (--force-with-lease) current branch to '{}'?", remote),
                "This overwrites remote history if the remote branch matches your last fetched commit.".to_string(),
                "Force Push",
                true,
            ),
            PendingConfirmAction::RevertCommit(oid) => {
                let s = oid.to_string();
                (
                    "Confirm Revert",
                    format!("Revert commit {} into the working tree?", &s[..7.min(s.len())]),
                    "The inverse changes will be applied for review and commit.".to_string(),
                    "Revert",
                    false,
                )
            }
            PendingConfirmAction::CherryPickCommit(oid) => {
                let s = oid.to_string();
                (
                    "Confirm Cherry-pick",
                    format!(
                        "Apply commit {} onto the current branch?",
                        &s[..7.min(s.len())]
                    ),
                    String::new(),
                    "Cherry-pick",
                    false,
                )
            }
        };

        let mut still_open = true;
        let mut cancel_clicked = false;
        let mut confirmed = false;

        egui::Window::new(title)
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(400.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&summary).strong()).wrap());
                if !detail.is_empty() {
                    ui.add_space(4.0);
                    let detail_color = if is_destructive {
                        egui::Color32::from_rgb(245, 175, 75)
                    } else {
                        egui::Color32::from_rgb(155, 163, 180)
                    };
                    ui.add(
                        egui::Label::new(egui::RichText::new(&detail).size(12.0).color(detail_color))
                            .wrap(),
                    );
                }

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let btn = if is_destructive {
                        egui::Button::new(
                            egui::RichText::new(confirm_label).color(egui::Color32::WHITE),
                        )
                        .fill(egui::Color32::from_rgb(185, 55, 55))
                    } else {
                        egui::Button::new(confirm_label)
                    };
                    if ui.add(btn).clicked() {
                        confirmed = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                });
            });

        if confirmed {
            self.pending = None;
            Some(action)
        } else {
            if !still_open || cancel_clicked {
                self.pending = None;
            }
            None
        }
    }
}
