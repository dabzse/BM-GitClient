// BM::GitClient — File system watcher
// Ported from src/watcher/RepositoryWatcher.h/.cpp
// SPDX-License-Identifier: AGPL-3.0-or-later

use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

pub struct RepositoryWatcher {
    _watcher: RecommendedWatcher,
    receiver: mpsc::Receiver<notify::Result<Event>>,
}

impl RepositoryWatcher {
    pub fn new(workdir: &Path) -> Result<Self, notify::Error> {
        let (tx, rx) = mpsc::channel();
        let mut watcher = RecommendedWatcher::new(
            move |res| {
                let _ = tx.send(res);
            },
            Config::default().with_poll_interval(Duration::from_secs(2)),
        )?;
        watcher.watch(workdir, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            receiver: rx,
        })
    }

    pub fn poll_events(&self) -> Vec<Event> {
        let mut events = Vec::new();
        while let Ok(Ok(event)) = self.receiver.try_recv() {
            // Ignore transient lockfiles inside .git
            let relevant = event.paths.iter().any(|p| {
                let s = p.to_string_lossy();
                !s.ends_with(".lock") && !s.contains("/.git/objects/")
            });
            if relevant {
                events.push(event);
            }
        }
        events
    }

    pub fn has_changes(&self) -> bool {
        !self.poll_events().is_empty()
    }
}
