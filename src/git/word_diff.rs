// BM::GitClient — Intra-line word/token diff computation
//
// Computes byte ranges of changed tokens between paired deletion/addition lines.
// SPDX-License-Identifier: AGPL-3.0-or-later

use std::ops::Range;

/// Maximum DP cell budget (`old_tokens * new_tokens`) before falling back to prefix/suffix diff.
const MAX_DP_CELLS: usize = 20_000;

/// Compute changed byte ranges `(old_ranges, new_ranges)` between two single lines
/// (excluding trailing `\r`/`\n` characters). Returns `(Vec::new(), Vec::new())` when
/// the lines have negligible similarity so completely rewritten blocks stay visually clean.
pub fn compute_word_diff(old_line: &str, new_line: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let old = old_line.trim_end_matches(['\n', '\r']);
    let new = new_line.trim_end_matches(['\n', '\r']);
    if old.is_empty() || new.is_empty() || old == new {
        return (Vec::new(), Vec::new());
    }

    let old_toks = tokenize(old);
    let new_toks = tokenize(new);
    if old_toks.is_empty() || new_toks.is_empty() {
        return (Vec::new(), Vec::new());
    }

    if old_toks.len().saturating_mul(new_toks.len()) > MAX_DP_CELLS {
        return fallback_prefix_suffix(old, new);
    }

    // Classic LCS table over token slices.
    let m = old_toks.len();
    let n = new_toks.len();
    let cols = n + 1;
    let mut dp = vec![0u16; (m + 1) * cols];

    for i in (0..m).rev() {
        let oi = &old[old_toks[i].clone()];
        for j in (0..n).rev() {
            let nj = &new[new_toks[j].clone()];
            dp[i * cols + j] = if oi == nj {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let mut matched_old = vec![false; m];
    let mut matched_new = vec![false; n];
    let mut matched_bytes = 0usize;

    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if old[old_toks[i].clone()] == new[new_toks[j].clone()] {
            matched_old[i] = true;
            matched_new[j] = true;
            matched_bytes += old_toks[i].len();
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }

    // Require meaningful anchor similarity (~25% of max line bytes) so completely unrelated
    // replacement lines keep solid line coloring instead of noisy per-character highlights.
    let max_len = old.len().max(new.len());
    if matched_bytes * 4 < max_len {
        return (Vec::new(), Vec::new());
    }

    let old_ranges = collect_unmatched_ranges(&old_toks, &matched_old);
    let new_ranges = collect_unmatched_ranges(&new_toks, &matched_new);
    (old_ranges, new_ranges)
}

fn collect_unmatched_ranges(tokens: &[Range<usize>], matched: &[bool]) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        if !matched[idx] {
            if let Some(last) = ranges.last_mut() {
                if last.end == tok.start {
                    last.end = tok.end;
                    continue;
                }
            }
            ranges.push(tok.clone());
        }
    }
    ranges
}

fn fallback_prefix_suffix(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut prefix = 0usize;
    for ((i, ca), (_, cb)) in old.char_indices().zip(new.char_indices()) {
        if ca != cb {
            break;
        }
        prefix = i + ca.len_utf8();
    }

    let mut old_end = old.len();
    let mut new_end = new.len();
    for (ca, cb) in old[prefix..].chars().rev().zip(new[prefix..].chars().rev()) {
        if ca != cb {
            break;
        }
        old_end -= ca.len_utf8();
        new_end -= cb.len_utf8();
    }

    let r_old = if prefix < old_end {
        vec![prefix..old_end]
    } else {
        Vec::new()
    };
    let r_new = if prefix < new_end {
        vec![prefix..new_end]
    } else {
        Vec::new()
    };
    (r_old, r_new)
}

/// Tokenize a line into word, whitespace, and punctuation UTF-8 byte ranges.
fn tokenize(s: &str) -> Vec<Range<usize>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Word,
        Space,
        Punct,
    }

    let classify = |c: char| -> Kind {
        if c.is_alphanumeric() || c == '_' {
            Kind::Word
        } else if c.is_whitespace() {
            Kind::Space
        } else {
            Kind::Punct
        }
    };

    let mut out = Vec::new();
    let mut cur_start = 0usize;
    let mut cur_kind: Option<Kind> = None;

    for (idx, ch) in s.char_indices() {
        let kind = classify(ch);
        match cur_kind {
            None => {
                cur_start = idx;
                cur_kind = Some(kind);
            }
            Some(prev) if prev == kind && kind != Kind::Punct => {}
            Some(_) => {
                out.push(cur_start..idx);
                cur_start = idx;
                cur_kind = Some(kind);
            }
        }
    }
    if cur_kind.is_some() {
        out.push(cur_start..s.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_diff_highlights_changed_tokens_only() {
        let (old_r, new_r) = compute_word_diff(
            "    let max_retries = 3;\n",
            "    let max_retries = 10;\r\n",
        );
        assert_eq!(old_r, vec![22..23]);
        assert_eq!(new_r, vec![22..24]);
    }

    #[test]
    fn word_diff_handles_utf8_boundaries_safely() {
        let old = "println!(\"héllo 🌍 world\");";
        let new = "println!(\"héllo 🚀 world\");";
        let (old_r, new_r) = compute_word_diff(old, new);
        assert_eq!(&old[old_r[0].clone()], "🌍");
        assert_eq!(&new[new_r[0].clone()], "🚀");
    }

    #[test]
    fn word_diff_ignores_completely_unrelated_lines() {
        let (old_r, new_r) = compute_word_diff(
            "fn alpha_completely_different_one() { return 123; }",
            "struct BetaStructCompletelyElse { field_xyz: bool }",
        );
        assert!(old_r.is_empty());
        assert!(new_r.is_empty());
    }
}
