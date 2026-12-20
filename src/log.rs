// BM::GitClient — Activity log
// SPDX-License-Identifier: AGPL-3.0-or-later

#![allow(dead_code)]

use chrono::{DateTime, Local};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind { Entry, File, Hint, Warning, Error }

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub kind: LogKind,
    pub text: String,
    pub title: String,
    pub status: char,
    pub timestamp: DateTime<Local>,
    pub children: Vec<LogEntry>,
    pub progress: Option<i32>,
}

impl LogEntry {
    pub fn new(kind: LogKind, text: &str, title: &str) -> Self {
        Self { kind, text: text.to_string(), title: title.to_string(),
            status: ' ', timestamp: Local::now(), children: Vec::new(), progress: None }
    }
    pub fn info(text: &str) -> Self { Self::new(LogKind::Entry, text, "") }
    pub fn warning(text: &str) -> Self { Self::new(LogKind::Warning, text, "") }
    pub fn error(text: &str) -> Self { Self::new(LogKind::Error, text, "") }
    pub fn add_child(&mut self, kind: LogKind, text: &str) -> &mut LogEntry {
        self.children.push(LogEntry::new(kind, text, ""));
        self.children.last_mut().unwrap()
    }
}

#[derive(Debug, Default)]
pub struct ActivityLog { entries: Vec<LogEntry> }

impl ActivityLog {
    pub fn new() -> Self { Self { entries: Vec::new() } }
    pub fn add(&mut self, entry: LogEntry) { self.entries.push(entry); }
    pub fn entries(&self) -> &[LogEntry] { &self.entries }
    pub fn clear(&mut self) { self.entries.clear(); }
    pub fn count(&self) -> usize { self.entries.len() }
}
