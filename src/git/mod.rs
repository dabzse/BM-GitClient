// BM::GitClient — Git module
//
// This module provides a safe, idiomatic Rust wrapper around git2-rs,
// mirroring the functionality of the C++ git namespace from Gittyup.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

#![allow(dead_code)]

pub mod blame;
pub mod branch;
pub mod commit;
pub mod config;
pub mod conflict;
pub mod diff;
pub mod error;
pub mod index;
pub mod lfs;
pub mod patch;
pub mod rebase;
pub mod reference;
pub mod remote;
pub mod repository;
pub mod revwalk;
pub mod signature;
pub mod stash;
pub mod submodule;
pub mod tag;
pub mod word_diff;

// Re-export key types at module level
pub use repository::Repository;
