// BM::GitClient — Dialogs module
//
// Ported from src/dialogs/ — all modal/window dialogs as egui windows.
// SPDX-License-Identifier: AGPL-3.0-or-later

pub mod about;
pub mod auth;
pub mod branch;
pub mod clone;
pub mod commit;
pub mod confirm;
pub mod file_history;
pub mod host;
pub mod merge;
pub mod onboarding;
pub mod remote;
pub mod settings;
pub mod ssh_key;
pub mod stash;
pub mod tag;
pub mod workspace;

/// Return `true` when Escape is pressed to dismiss an active dialog.
pub(crate) fn close_on_escape(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape))
}
