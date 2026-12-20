// BM::GitClient — Signature wrapper
//
// Wraps git2::Signature, ported from src/git/Signature.h/.cpp
//
// SPDX-License-Identifier: AGPL-3.0-or-later

use chrono::{DateTime, Local, TimeZone, Utc};
use std::fmt;

/// A git signature (author or committer) with name, email, and timestamp.
#[derive(Clone, Debug)]
pub struct Signature {
    pub name: String,
    pub email: String,
    pub time: DateTime<Utc>,
}

impl Signature {
    /// Create a new signature with the current time.
    pub fn now(name: &str, email: &str) -> Self {
        Self {
            name: name.to_string(),
            email: email.to_string(),
            time: Utc::now(),
        }
    }

    /// Create a signature with a specific time.
    pub fn with_time(name: &str, email: &str, time: DateTime<Utc>) -> Self {
        Self {
            name: name.to_string(),
            email: email.to_string(),
            time,
        }
    }

    /// Create from a git2 signature.
    pub fn from_git2(sig: &git2::Signature<'_>) -> Self {
        let time = sig.when();
        let secs = time.seconds();
        let _offset_minutes = time.offset_minutes();
        let dt = Utc
            .timestamp_opt(secs, 0)
            .single()
            .unwrap_or_else(Utc::now);

        Self {
            name: sig.name().unwrap_or("Unknown").to_string(),
            email: sig.email().unwrap_or("").to_string(),
            time: dt,
        }
    }

    /// Convert to a git2 signature.
    pub fn to_git2(&self) -> Result<git2::Signature<'static>, git2::Error> {
        let time = git2::Time::new(self.time.timestamp(), 0);
        git2::Signature::new(&self.name, &self.email, &time)
    }

    /// Get the local time representation.
    pub fn local_time(&self) -> DateTime<Local> {
        self.time.with_timezone(&Local)
    }

    /// Check if the signature has valid data.
    pub fn is_valid(&self) -> bool {
        !self.name.is_empty()
    }

    /// Format as a short date string.
    pub fn date_string(&self) -> String {
        self.local_time().format("%Y-%m-%d %H:%M").to_string()
    }

    /// Format as a relative time string (e.g. "2 hours ago").
    pub fn relative_date(&self) -> String {
        let now = Utc::now();
        let duration = now.signed_duration_since(self.time);

        if duration.num_seconds() < 60 {
            "just now".to_string()
        } else if duration.num_minutes() < 60 {
            let m = duration.num_minutes();
            format!("{} minute{} ago", m, if m == 1 { "" } else { "s" })
        } else if duration.num_hours() < 24 {
            let h = duration.num_hours();
            format!("{} hour{} ago", h, if h == 1 { "" } else { "s" })
        } else if duration.num_days() < 30 {
            let d = duration.num_days();
            format!("{} day{} ago", d, if d == 1 { "" } else { "s" })
        } else if duration.num_days() < 365 {
            let m = duration.num_days() / 30;
            format!("{} month{} ago", m, if m == 1 { "" } else { "s" })
        } else {
            let y = duration.num_days() / 365;
            format!("{} year{} ago", y, if y == 1 { "" } else { "s" })
        }
    }
}

impl fmt::Display for Signature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} <{}>", self.name, self.email)
    }
}
