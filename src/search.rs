// BM::GitClient — Full-text search module
//
// Searches across commit messages, file paths, and file content.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::commit::Commit;

/// What kind of match was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchMatchKind {
    /// Match in a commit message.
    CommitMessage,
    /// Match in a file path within a commit's diff.
    FilePath,
    /// Match in file content (with line number and content preview).
    FileContent { line_number: u32, line_preview: String },
    /// Match in author/committer name or email.
    Author,
}

/// A single search result.
#[derive(Debug, Clone)]
pub struct SearchResult {
    /// The commit that contains the match.
    pub commit_id: git2::Oid,
    /// Short commit ID for display.
    pub short_id: String,
    /// Commit summary for context.
    pub summary: String,
    /// The kind of match.
    pub kind: SearchMatchKind,
    /// The matched text snippet (highlighted).
    pub matched_text: String,
    /// The file path (if applicable).
    pub file_path: Option<String>,
}

/// Search options.
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// The search query string.
    pub query: String,
    /// Search in commit messages.
    pub search_messages: bool,
    /// Search in file paths.
    pub search_paths: bool,
    /// Search in file content.
    pub search_content: bool,
    /// Search in author/committer.
    pub search_authors: bool,
    /// Case-insensitive search.
    pub case_insensitive: bool,
    /// Maximum number of results.
    pub max_results: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            search_messages: true,
            search_paths: true,
            search_content: true,
            search_authors: true,
            case_insensitive: true,
            max_results: 200,
        }
    }
}

/// Perform a search across commits in the repository.
pub fn search(
    repo: &git2::Repository,
    commits: &[Commit],
    options: &SearchOptions,
) -> Vec<SearchResult> {
    if options.query.is_empty() {
        return Vec::new();
    }

    let query = if options.case_insensitive {
        options.query.to_lowercase()
    } else {
        options.query.clone()
    };

    let mut results = Vec::new();

    for commit in commits {
        if results.len() >= options.max_results {
            break;
        }

        // Search commit messages
        if options.search_messages {
            let message = commit.message();
            let search_in = if options.case_insensitive {
                message.to_lowercase()
            } else {
                message.to_string()
            };
            if search_in.contains(&query) {
                let snippet = extract_snippet(message, &options.query, options.case_insensitive);
                results.push(SearchResult {
                    commit_id: commit.id(),
                    short_id: commit.short_id(),
                    summary: commit.summary().to_string(),
                    kind: SearchMatchKind::CommitMessage,
                    matched_text: snippet,
                    file_path: None,
                });
            }
        }

        // Search author / committer
        if options.search_authors {
            let author_str = commit.author().to_string();
            let committer_str = commit.committer().to_string();
            let search_author = if options.case_insensitive {
                author_str.to_lowercase()
            } else {
                author_str.clone()
            };
            let search_committer = if options.case_insensitive {
                committer_str.to_lowercase()
            } else {
                committer_str.clone()
            };
            if search_author.contains(&query) || search_committer.contains(&query) {
                results.push(SearchResult {
                    commit_id: commit.id(),
                    short_id: commit.short_id(),
                    summary: commit.summary().to_string(),
                    kind: SearchMatchKind::Author,
                    matched_text: author_str,
                    file_path: None,
                });
            }
        }

        // Search file paths and content (requires computing diff)
        if (options.search_paths || options.search_content) && results.len() < options.max_results {
            if let Ok(diff) = commit.diff(repo, None, 0, false) {
                for delta in diff.deltas() {
                    if results.len() >= options.max_results {
                        break;
                    }

                    // Search file paths
                    if options.search_paths {
                        let path = delta.new_path.as_deref()
                            .or(delta.old_path.as_deref())
                            .unwrap_or("");
                        let search_path = if options.case_insensitive {
                            path.to_lowercase()
                        } else {
                            path.to_string()
                        };
                        if search_path.contains(&query) {
                            results.push(SearchResult {
                                commit_id: commit.id(),
                                short_id: commit.short_id(),
                                summary: commit.summary().to_string(),
                                kind: SearchMatchKind::FilePath,
                                matched_text: path.to_string(),
                                file_path: Some(path.to_string()),
                            });
                        }
                    }
                }
            }
        }
    }

    results
}

/// Search file content using `git grep` functionality.
pub fn search_working_tree(
    repo: &git2::Repository,
    query: &str,
    case_insensitive: bool,
    max_results: usize,
) -> Vec<WorkingTreeMatch> {
    let _workdir = match repo.workdir() {
        Some(w) => w,
        None => return Vec::new(),
    };

    let mut results = Vec::new();

    // Walk the HEAD tree and search file contents
    if let Ok(head) = repo.head() {
        if let Some(target) = head.target() {
            if let Ok(commit) = repo.find_commit(target) {
                if let Ok(tree) = commit.tree() {
                    tree.walk(git2::TreeWalkMode::PreOrder, |dir, entry| {
                        if results.len() >= max_results {
                            return git2::TreeWalkResult::Abort;
                        }

                        if entry.kind() != Some(git2::ObjectType::Blob) {
                            return git2::TreeWalkResult::Ok;
                        }

                        let path = if dir.is_empty() {
                            entry.name().unwrap_or("").to_string()
                        } else {
                            format!("{}{}", dir, entry.name().unwrap_or(""))
                        };

                        // Read blob content
                        if let Ok(blob) = repo.find_blob(entry.id()) {
                            if !blob.is_binary() {
                                let content = String::from_utf8_lossy(blob.content());
                                let query_match = if case_insensitive {
                                    query.to_lowercase()
                                } else {
                                    query.to_string()
                                };

                                for (line_no, line) in content.lines().enumerate() {
                                    if results.len() >= max_results {
                                        break;
                                    }
                                    let search_line = if case_insensitive {
                                        line.to_lowercase()
                                    } else {
                                        line.to_string()
                                    };
                                    if search_line.contains(&query_match) {
                                        results.push(WorkingTreeMatch {
                                            file_path: path.clone(),
                                            line_number: (line_no + 1) as u32,
                                            line_content: line.to_string(),
                                        });
                                    }
                                }
                            }
                        }

                        git2::TreeWalkResult::Ok
                    }).ok();
                }
            }
        }
    }

    results
}

/// A match found in the working tree.
#[derive(Debug, Clone)]
pub struct WorkingTreeMatch {
    pub file_path: String,
    pub line_number: u32,
    pub line_content: String,
}

/// Extract a UTF-8-safe snippet around the matched text.
fn extract_snippet(text: &str, query: &str, case_insensitive: bool) -> String {
    let search_text = if case_insensitive { text.to_lowercase() } else { text.to_string() };
    let search_query = if case_insensitive { query.to_lowercase() } else { query.to_string() };
    if let Some(pos) = search_text.find(&search_query) {
        // When lowercasing changes byte length, clamp conservatively to original string bounds.
        let mut start = pos.min(text.len()).saturating_sub(30);
        while start > 0 && !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (pos + search_query.len() + 30).min(text.len());
        while end < text.len() && !text.is_char_boundary(end) {
            end += 1;
        }
        let mut snippet = String::new();
        if start > 0 { snippet.push_str("…"); }
        snippet.push_str(&text[start..end].replace('\n', " "));
        if end < text.len() { snippet.push_str("…"); }
        snippet
    } else {
        text.lines().next().unwrap_or("").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_snippet_handles_utf8_boundaries_safely() {
        let msg = "Fix — café ☕ rendering across dark/light modes with long description after match";
        let snippet = extract_snippet(msg, "café", true);
        assert!(snippet.contains("café"));
    }
}
