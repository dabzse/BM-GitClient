// BM::GitClient — Conflict marker parser and per-chunk resolver
// SPDX-License-Identifier: AGPL-3.0-or-later

/// Choice for resolving an individual conflict chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChunkChoice {
    Ours,
    Theirs,
    Both,
}

/// A parsed `<<<<<<<` ... `=======` ... `>>>>>>>` conflict region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictBlock {
    pub index: usize,
    pub ours_label: String,
    pub theirs_label: String,
    pub ours_lines: Vec<String>,
    pub theirs_lines: Vec<String>,
}

/// A segment of a conflicted file: either clean text or a conflict block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictSegment {
    Clean(Vec<String>),
    Conflict(ConflictBlock),
}

/// Parse conflict marker blocks from file contents (supports optional diff3 `|||||||` base).
///
/// Returns `(segments, conflict_count)`. Malformed markers fall back cleanly to clean text.
pub fn parse_conflict_segments(text: &str) -> (Vec<ConflictSegment>, usize) {
    let lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut segments: Vec<ConflictSegment> = Vec::new();
    let mut clean_buf: Vec<String> = Vec::new();
    let mut conflict_count = 0usize;
    let mut i = 0usize;

    while i < lines.len() {
        let trimmed = lines[i].trim_end_matches(&['\r', '\n'][..]);
        if let Some(rest) = trimmed.strip_prefix("<<<<<<<") {
            let ours_label = rest.trim().to_string();
            let mut ours_lines = Vec::new();
            let mut theirs_lines = Vec::new();
            let mut j = i + 1;
            let mut section = 0u8; // 0 = ours, 1 = base (skip), 2 = theirs
            let mut end_idx = None;
            let mut theirs_label = String::new();

            while j < lines.len() {
                let inner = lines[j].trim_end_matches(&['\r', '\n'][..]);
                if inner.starts_with("|||||||") && section == 0 {
                    section = 1;
                } else if inner.starts_with("=======") && section < 2 {
                    section = 2;
                } else if let Some(t_rest) = inner.strip_prefix(">>>>>>>") {
                    if section == 2 {
                        theirs_label = t_rest.trim().to_string();
                        end_idx = Some(j);
                        break;
                    }
                } else {
                    match section {
                        0 => ours_lines.push(lines[j].clone()),
                        2 => theirs_lines.push(lines[j].clone()),
                        _ => {}
                    }
                }
                j += 1;
            }

            if let Some(end_j) = end_idx {
                if !clean_buf.is_empty() {
                    segments.push(ConflictSegment::Clean(std::mem::take(&mut clean_buf)));
                }
                segments.push(ConflictSegment::Conflict(ConflictBlock {
                    index: conflict_count,
                    ours_label,
                    theirs_label,
                    ours_lines,
                    theirs_lines,
                }));
                conflict_count += 1;
                i = end_j + 1;
                continue;
            }
        }
        clean_buf.push(lines[i].clone());
        i += 1;
    }

    if !clean_buf.is_empty() {
        segments.push(ConflictSegment::Clean(clean_buf));
    }

    (segments, conflict_count)
}

/// Replace conflict block `target_block_idx` in `text` with `choice`.
///
/// Returns `(updated_text, remaining_conflict_count)`.
pub fn resolve_conflict_block(
    text: &str,
    target_block_idx: usize,
    choice: ConflictChunkChoice,
) -> std::result::Result<(String, usize), String> {
    let (segments, count) = parse_conflict_segments(text);
    if target_block_idx >= count {
        return Err(format!(
            "Conflict #{} not found ({} block(s) present)",
            target_block_idx + 1,
            count
        ));
    }

    let mut out = String::with_capacity(text.len());
    for seg in segments {
        match seg {
            ConflictSegment::Clean(lines) => {
                for l in lines {
                    out.push_str(&l);
                }
            }
            ConflictSegment::Conflict(block) => {
                if block.index == target_block_idx {
                    match choice {
                        ConflictChunkChoice::Ours => {
                            for l in block.ours_lines {
                                out.push_str(&l);
                            }
                        }
                        ConflictChunkChoice::Theirs => {
                            for l in block.theirs_lines {
                                out.push_str(&l);
                            }
                        }
                        ConflictChunkChoice::Both => {
                            for l in block.ours_lines {
                                out.push_str(&l);
                            }
                            for l in block.theirs_lines {
                                out.push_str(&l);
                            }
                        }
                    }
                } else {
                    out.push_str("<<<<<<<");
                    if !block.ours_label.is_empty() {
                        out.push(' ');
                        out.push_str(&block.ours_label);
                    }
                    out.push('\n');
                    for l in block.ours_lines {
                        out.push_str(&l);
                    }
                    out.push_str("=======\n");
                    for l in block.theirs_lines {
                        out.push_str(&l);
                    }
                    out.push_str(">>>>>>>");
                    if !block.theirs_label.is_empty() {
                        out.push(' ');
                        out.push_str(&block.theirs_label);
                    }
                    out.push('\n');
                }
            }
        }
    }

    Ok((out, count.saturating_sub(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_resolve_multiple_conflict_chunks() {
        let input = "header\n<<<<<<< HEAD\nours1\n=======\ntheirs1\n>>>>>>> feat\nmid\n<<<<<<< HEAD\nours2\n||||||| base\nbase2\n=======\ntheirs2\n>>>>>>> feat\nfooter\n";
        let (segs, count) = parse_conflict_segments(input);
        assert_eq!(count, 2);
        assert_eq!(segs.len(), 5);

        let (step1, rem1) = resolve_conflict_block(input, 0, ConflictChunkChoice::Both).unwrap();
        assert_eq!(rem1, 1);
        assert!(step1.contains("ours1\ntheirs1\nmid\n"));

        let (step2, rem2) = resolve_conflict_block(&step1, 0, ConflictChunkChoice::Theirs).unwrap();
        assert_eq!(rem2, 0);
        assert_eq!(step2, "header\nours1\ntheirs1\nmid\ntheirs2\nfooter\n");
    }
}
