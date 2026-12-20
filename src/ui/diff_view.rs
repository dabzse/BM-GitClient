// BM::GitClient — Virtualized, syntax-highlighted Diff view with word-diff, search, hunk jump & image preview
// SPDX-License-Identifier: AGPL-3.0-or-later

use super::syntax::StyledSpan;
use crate::app::{CachedImageTextures, GitClientApp, UploadedImageTexture};
use crate::git::conflict::{
    parse_conflict_segments, ConflictChunkChoice, ConflictSegment,
};
use crate::git::diff::DiffStatus;
use crate::git::patch::{Hunk, LineOrigin, Patch, PatchLine};
use crate::git::repository::ConflictSide;
use crate::repo_state::{
    is_supported_image_path, DecodedImage, DiffViewMode, HighlightedPatch, InspectorTarget,
    SplitDiffRow, SplitSide, UnifiedDiffRow, WorkingFileTarget,
};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

struct DiffPalette {
    addition_bg: egui::Color32,
    deletion_bg: egui::Color32,
    addition_word_bg: egui::Color32,
    deletion_word_bg: egui::Color32,
    search_match_bg: egui::Color32,
    filler_bg: egui::Color32,
    addition_gutter: egui::Color32,
    deletion_gutter: egui::Color32,
    context_fg: egui::Color32,
    hunk_header_bg: egui::Color32,
    hunk_header_fg: egui::Color32,
    line_no_fg: egui::Color32,
    file_header_bg: egui::Color32,
    binary_fg: egui::Color32,
}

impl DiffPalette {
    fn for_mode(dark_mode: bool) -> Self {
        if dark_mode {
            Self {
                addition_bg: egui::Color32::from_rgba_premultiplied(24, 68, 32, 160),
                deletion_bg: egui::Color32::from_rgba_premultiplied(78, 24, 28, 160),
                addition_word_bg: egui::Color32::from_rgba_premultiplied(38, 130, 58, 235),
                deletion_word_bg: egui::Color32::from_rgba_premultiplied(145, 36, 44, 235),
                search_match_bg: egui::Color32::from_rgba_premultiplied(165, 120, 22, 235),
                filler_bg: egui::Color32::from_rgb(21, 24, 31),
                addition_gutter: egui::Color32::from_rgb(80, 205, 105),
                deletion_gutter: egui::Color32::from_rgb(235, 90, 90),
                context_fg: egui::Color32::from_rgb(155, 160, 175),
                hunk_header_bg: egui::Color32::from_rgb(34, 46, 74),
                hunk_header_fg: egui::Color32::from_rgb(135, 180, 240),
                line_no_fg: egui::Color32::from_rgb(100, 106, 124),
                file_header_bg: egui::Color32::from_rgb(30, 35, 48),
                binary_fg: egui::Color32::from_rgb(195, 150, 95),
            }
        } else {
            Self {
                addition_bg: egui::Color32::from_rgb(224, 247, 228),
                deletion_bg: egui::Color32::from_rgb(252, 228, 228),
                addition_word_bg: egui::Color32::from_rgb(166, 232, 178),
                deletion_word_bg: egui::Color32::from_rgb(245, 172, 175),
                search_match_bg: egui::Color32::from_rgb(255, 228, 118),
                filler_bg: egui::Color32::from_rgb(243, 245, 249),
                addition_gutter: egui::Color32::from_rgb(25, 130, 50),
                deletion_gutter: egui::Color32::from_rgb(185, 35, 45),
                context_fg: egui::Color32::from_rgb(95, 102, 118),
                hunk_header_bg: egui::Color32::from_rgb(225, 236, 250),
                hunk_header_fg: egui::Color32::from_rgb(40, 85, 155),
                line_no_fg: egui::Color32::from_rgb(130, 135, 148),
                file_header_bg: egui::Color32::from_rgb(236, 240, 246),
                binary_fg: egui::Color32::from_rgb(145, 95, 40),
            }
        }
    }
}

enum DiffAction {
    StageFile(String),
    UnstageFile(String),
    DiscardFile(String, bool),
    ResolveConflict(String, ConflictSide),
    ResolveConflictChunk(String, usize, ConflictChunkChoice),
    StageHunk(String, Hunk),
    UnstageHunk(String, Hunk),
    DiscardHunk(String, Hunk),
    StageLines(String, Hunk, BTreeSet<usize>),
    UnstageLines(String, Hunk, BTreeSet<usize>),
    DiscardLines(String, Hunk, BTreeSet<usize>),
    OpenInEditor(String),
    CopyPatchText,
}

/// Render the cached diff view for the selected commit, comparison, or working-tree file.
pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    let mono_size = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Monospace)
        .map(|f| f.size)
        .unwrap_or(12.0);
    let row_h = (mono_size + 6.0).max(18.0);

    let inspector_snapshot: InspectorTarget;
    let working_target: Option<WorkingFileTarget>;
    let highlighted_patch: Option<HighlightedPatch>;
    let mut action: Option<DiffAction> = None;
    let diff_mode: DiffViewMode;
    let palette = DiffPalette::for_mode(app.dark_mode);
    let wrap_lines = app.settings.diff.wrap_lines;
    let can_open_in_editor: bool;

    let (hp, diff_search_query, scroll_target_row, conflict_text) = {
        let settings = &app.settings;
        let highlighter = &app.highlighter;
        let tab = &mut app.tabs[tab_idx];
        inspector_snapshot = tab.inspector.clone();

        match inspector_snapshot.clone() {
            InspectorTarget::WorkingTree => {
                let Some(ref target) = tab.selected_working_file else {
                    render_empty(ui, "Select a staged or unstaged file to inspect its diff");
                    return;
                };
                working_target = Some(target.clone());
                highlighted_patch = tab
                    .snapshot
                    .ensure_working_file_diff(&tab.repo, target, settings, highlighter)
                    .and_then(|cached| cached.patch.clone());
            }
            InspectorTarget::Commit(oid) => {
                working_target = None;
                let Some(file_idx) = tab.selected_file else {
                    render_empty(ui, "Select a file from Changed Files");
                    return;
                };
                highlighted_patch = tab
                    .snapshot
                    .ensure_commit_details(&tab.repo, oid, settings, highlighter)
                    .and_then(|c| c.patches.get(file_idx).cloned());
            }
            InspectorTarget::Compare { base, target } => {
                working_target = None;
                let Some(file_idx) = tab.selected_file else {
                    render_empty(ui, "Select a file from Changed Files");
                    return;
                };
                highlighted_patch = tab
                    .snapshot
                    .ensure_compare_details(&tab.repo, base, target, settings, highlighter)
                    .and_then(|c| c.patches.get(file_idx).cloned());
            }
            InspectorTarget::None => {
                render_empty(ui, "Select a commit to view diffs");
                return;
            }
        }

        let Some(hp) = highlighted_patch else {
            render_empty(ui, "No diff available for this selection");
            return;
        };

        can_open_in_editor = tab
            .repo
            .workdir()
            .is_some_and(|wd| wd.join(&hp.patch.path).exists());

        let conflict_text = if working_target.is_some() && hp.patch.status == DiffStatus::Conflicted
        {
            tab.repo.read_workdir_file(&hp.patch.path).ok()
        } else {
            None
        };

        render_file_header(
            ui,
            &hp,
            &palette,
            working_target.as_ref(),
            can_open_in_editor,
            &mut tab.diff_mode,
            &mut tab.diff_search_query,
            &mut tab.diff_search_match_idx,
            &mut tab.diff_hunk_cursor,
            &mut tab.diff_scroll_target_row,
            &mut action,
        );

        diff_mode = tab.diff_mode;
        let query = tab.diff_search_query.clone();
        let target_row = tab.diff_scroll_target_row.take();
        (hp, query, target_row, conflict_text)
    };

    if let Some(ref text) = conflict_text {
        render_conflict_resolver(
            ui,
            &hp.patch.path,
            text,
            mono_size,
            &palette,
            &mut action,
        );
        handle_action(app, action);
        return;
    }

    if hp.patch.is_binary {
        if is_supported_image_path(&hp.patch.path) {
            render_binary_image_preview(
                &mut app.tabs[tab_idx],
                ui,
                &inspector_snapshot,
                working_target.as_ref(),
                &hp.patch.path,
            );
        } else {
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new("  Binary file — diff not shown")
                    .color(palette.binary_fg)
                    .italics(),
            );
        }
        handle_action(app, action);
        return;
    }

    if hp.patch.hunks.is_empty() {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("  (Empty file or mode-only change)")
                .color(palette.context_fg)
                .italics(),
        );
        handle_action(app, action);
        return;
    }

    let query_lower = diff_search_query.trim().to_ascii_lowercase();
    let scroll_offset_y = scroll_target_row.map(|r| r as f32 * row_h);
    let mut selected_lines = std::mem::take(&mut app.tabs[tab_idx].diff_selected_lines);

    match diff_mode {
        DiffViewMode::Unified => {
            if wrap_lines {
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("diff_unified_wrap_scroll")
                    .auto_shrink([false; 2]);
                if let Some(y) = scroll_offset_y {
                    scroll = scroll.vertical_scroll_offset(y);
                }
                scroll.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in &hp.unified_rows {
                        render_unified_row(
                            ui,
                            row,
                            &hp,
                            &palette,
                            working_target.as_ref(),
                            &mut selected_lines,
                            true,
                            mono_size,
                            row_h,
                            &query_lower,
                            &mut action,
                        );
                    }
                });
            } else {
                let total_rows = hp.unified_rows.len();
                let mut scroll = egui::ScrollArea::both()
                    .id_salt("diff_unified_scroll")
                    .auto_shrink([false; 2]);
                if let Some(y) = scroll_offset_y {
                    scroll = scroll.vertical_scroll_offset(y);
                }
                scroll.show_rows(ui, row_h, total_rows, |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in &hp.unified_rows[range] {
                        render_unified_row(
                            ui,
                            row,
                            &hp,
                            &palette,
                            working_target.as_ref(),
                            &mut selected_lines,
                            false,
                            mono_size,
                            row_h,
                            &query_lower,
                            &mut action,
                        );
                    }
                });
            }
        }
        DiffViewMode::Split => {
            let total_rows = hp.split_rows.len();
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("diff_split_vscroll")
                .auto_shrink([false; 2]);
            if let Some(y) = scroll_offset_y {
                scroll = scroll.vertical_scroll_offset(y);
            }
            scroll.show_rows(ui, row_h, total_rows, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &hp.split_rows[range] {
                    render_split_row(
                        ui,
                        row,
                        &hp,
                        &palette,
                        working_target.as_ref(),
                        &mut selected_lines,
                        mono_size,
                        row_h,
                        &query_lower,
                        &mut action,
                    );
                }
            });
        }
    }

    app.tabs[tab_idx].diff_selected_lines = selected_lines;
    handle_action(app, action);
}

fn handle_action(app: &mut GitClientApp, action: Option<DiffAction>) {
    if let Some(act) = action {
        match act {
            DiffAction::StageFile(p) => app.request_stage_files(vec![p]),
            DiffAction::UnstageFile(p) => app.unstage_files(&[p.as_str()]),
            DiffAction::DiscardFile(p, u) => app.request_discard_files(vec![p], u),
            DiffAction::ResolveConflict(p, side) => app.resolve_conflict(&p, side),
            DiffAction::ResolveConflictChunk(p, idx, choice) => {
                app.resolve_conflict_chunk(&p, idx, choice);
            }
            DiffAction::StageHunk(p, h) => app.stage_hunk(&p, &h),
            DiffAction::UnstageHunk(p, h) => app.unstage_hunk(&p, &h),
            DiffAction::DiscardHunk(p, h) => app.request_discard_hunk(p, h),
            DiffAction::StageLines(p, h, sel) => app.stage_lines(&p, &h, &sel),
            DiffAction::UnstageLines(p, h, sel) => app.unstage_lines(&p, &h, &sel),
            DiffAction::DiscardLines(p, h, sel) => app.request_discard_lines(p, h, sel),
            DiffAction::OpenInEditor(p) => app.open_path_in_editor(&p),
            DiffAction::CopyPatchText => app.set_ok("Copied unified diff patch to clipboard"),
        }
    }
}

fn render_conflict_resolver(
    ui: &mut egui::Ui,
    path: &str,
    text: &str,
    mono_size: f32,
    palette: &DiffPalette,
    action: &mut Option<DiffAction>,
) {
    let (segments, conflict_count) = parse_conflict_segments(text);
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if conflict_count == 0 {
            ui.colored_label(
                egui::Color32::from_rgb(100, 200, 120),
                "All conflict markers resolved — click 'Mark Resolved' in the header to stage.",
            );
        } else {
            ui.colored_label(
                egui::Color32::from_rgb(245, 165, 90),
                format!("{} unresolved conflict chunk(s) — pick Ours, Theirs, or Both per chunk:", conflict_count),
            );
        }
    });
    ui.add_space(4.0);

    egui::ScrollArea::vertical()
        .id_salt("conflict_resolver_scroll")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            for seg in &segments {
                match seg {
                    ConflictSegment::Clean(lines) => {
                        let snippet: String = if lines.len() <= 6 {
                            lines.concat()
                        } else {
                            let head: String = lines[..2].concat();
                            let tail: String = lines[lines.len() - 2..].concat();
                            format!("{}  … ({} unchanged lines) …\n{}", head, lines.len() - 4, tail)
                        };
                        if !snippet.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(snippet.trim_end_matches('\n'))
                                        .monospace()
                                        .size((mono_size - 1.0).max(10.0))
                                        .color(palette.context_fg),
                                )
                                .wrap(),
                            );
                        }
                    }
                    ConflictSegment::Conflict(block) => {
                        egui::Frame::default()
                            .fill(ui.visuals().faint_bg_color)
                            .stroke(egui::Stroke::new(
                                1.0,
                                egui::Color32::from_rgb(160, 95, 195),
                            ))
                            .inner_margin(egui::Margin::same(8))
                            .corner_radius(egui::CornerRadius::same(4))
                            .show(ui, |ui| {
                                crate::ui::right_left_row(
                                    ui,
                                    0.0,
                                    |ui| {
                                        if ui.small_button("Accept Both").clicked() {
                                            *action = Some(DiffAction::ResolveConflictChunk(
                                                path.to_string(),
                                                block.index,
                                                ConflictChunkChoice::Both,
                                            ));
                                        }
                                        if ui.small_button("Accept Theirs").clicked() {
                                            *action = Some(DiffAction::ResolveConflictChunk(
                                                path.to_string(),
                                                block.index,
                                                ConflictChunkChoice::Theirs,
                                            ));
                                        }
                                        if ui.small_button("Accept Ours").clicked() {
                                            *action = Some(DiffAction::ResolveConflictChunk(
                                                path.to_string(),
                                                block.index,
                                                ConflictChunkChoice::Ours,
                                            ));
                                        }
                                    },
                                    |ui| {
                                        let label = if block.ours_label.is_empty()
                                            && block.theirs_label.is_empty()
                                        {
                                            format!("Conflict #{}", block.index + 1)
                                        } else {
                                            format!(
                                                "Conflict #{}  ({} vs {})",
                                                block.index + 1,
                                                block.ours_label,
                                                block.theirs_label
                                            )
                                        };
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(label)
                                                    .strong()
                                                    .size(11.5)
                                                    .color(egui::Color32::from_rgb(230, 175, 255)),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );

                                ui.add_space(4.0);
                                let ours_text: String = block.ours_lines.concat();
                                let theirs_text: String = block.theirs_lines.concat();
                                ui.columns(2, |cols| {
                                    egui::Frame::default()
                                        .fill(palette.addition_bg)
                                        .inner_margin(egui::Margin::same(6))
                                        .corner_radius(egui::CornerRadius::same(3))
                                        .show(&mut cols[0], |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Ours{}",
                                                    if block.ours_label.is_empty() {
                                                        String::new()
                                                    } else {
                                                        format!(" ({})", block.ours_label)
                                                    }
                                                ))
                                                .small()
                                                .strong()
                                                .color(palette.addition_gutter),
                                            );
                                            ui.label(
                                                egui::RichText::new(
                                                    if ours_text.is_empty() {
                                                        "(empty)"
                                                    } else {
                                                        ours_text.trim_end_matches('\n')
                                                    },
                                                )
                                                .monospace()
                                                .size((mono_size - 0.5).max(10.0)),
                                            );
                                        });

                                    egui::Frame::default()
                                        .fill(palette.deletion_bg)
                                        .inner_margin(egui::Margin::same(6))
                                        .corner_radius(egui::CornerRadius::same(3))
                                        .show(&mut cols[1], |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "Theirs{}",
                                                    if block.theirs_label.is_empty() {
                                                        String::new()
                                                    } else {
                                                        format!(" ({})", block.theirs_label)
                                                    }
                                                ))
                                                .small()
                                                .strong()
                                                .color(palette.deletion_gutter),
                                            );
                                            ui.label(
                                                egui::RichText::new(
                                                    if theirs_text.is_empty() {
                                                        "(empty)"
                                                    } else {
                                                        theirs_text.trim_end_matches('\n')
                                                    },
                                                )
                                                .monospace()
                                                .size((mono_size - 0.5).max(10.0)),
                                            );
                                        });
                                });
                            });
                        ui.add_space(6.0);
                    }
                }
            }
        });
}

fn render_binary_image_preview(
    tab: &mut crate::app::RepoTab,
    ui: &mut egui::Ui,
    inspector: &InspectorTarget,
    working_target: Option<&WorkingFileTarget>,
    path: &str,
) {
    let wt_key = working_target
        .map(|w| format!("{}:{}:{}", w.staged, w.is_untracked, w.path))
        .unwrap_or_default();
    let cache_key = format!("{:?}|{}|{}", inspector, wt_key, path);

    let needs_load = tab
        .image_diff_cache
        .as_ref()
        .is_none_or(|c| c.key != cache_key);

    if needs_load {
        let loaded = tab
            .snapshot
            .load_image_diff(&tab.repo, inspector, working_target, path);
        let ctx = ui.ctx();
        let to_tex = |tag: &str, dec: DecodedImage| -> Option<UploadedImageTexture> {
            let img = egui::ColorImage::from_rgba_unmultiplied([dec.width, dec.height], &dec.rgba);
            let texture = ctx.load_texture(
                format!("img_diff_{}_{}", tag, cache_key),
                img,
                egui::TextureOptions::LINEAR,
            );
            Some(UploadedImageTexture {
                width: dec.width,
                height: dec.height,
                byte_len: dec.byte_len,
                texture,
            })
        };
        tab.image_diff_cache = Some(match loaded {
            Some(pair) => {
                let old = pair.old.and_then(|d| to_tex("old", d));
                let new = pair.new.and_then(|d| to_tex("new", d));
                CachedImageTextures {
                    key: cache_key,
                    old,
                    new,
                }
            }
            None => CachedImageTextures {
                key: cache_key,
                old: None,
                new: None,
            },
        });
    }

    let Some(ref cache) = tab.image_diff_cache else {
        return;
    };

    if cache.old.is_none() && cache.new.is_none() {
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new("  Image binary — unable to decode preview")
                .italics()
                .weak(),
        );
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("img_diff_scroll")
        .show(ui, |ui| {
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                render_image_pane(&mut cols[0], "Before", cache.old.as_ref());
                render_image_pane(&mut cols[1], "After", cache.new.as_ref());
            });
        });
}

fn render_image_pane(
    ui: &mut egui::Ui,
    title: &str,
    tex_opt: Option<&UploadedImageTexture>,
) {
    let frame = egui::Frame::default()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::same(10))
        .corner_radius(egui::CornerRadius::same(4));
    frame.show(ui, |ui| {
        ui.set_min_height(160.0);
        match tex_opt {
            Some(info) => {
                ui.horizontal(|ui| {
                    ui.strong(title);
                    ui.label(
                        egui::RichText::new(format!(
                            "{}×{} px ({:.1} KiB)",
                            info.width,
                            info.height,
                            info.byte_len as f64 / 1024.0
                        ))
                        .small()
                        .weak(),
                    );
                });
                ui.add_space(6.0);
                let max_w = ui.available_width().max(80.0);
                let max_h = 320.0f32;
                let w = info.width as f32;
                let h = info.height as f32;
                let scale = (max_w / w).min(max_h / h).min(1.0);
                let size = egui::vec2((w * scale).max(16.0), (h * scale).max(16.0));
                ui.image((info.texture.id(), size));
            }
            None => {
                ui.strong(title);
                ui.add_space(8.0);
                ui.weak("(not present in this version)");
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_unified_row(
    ui: &mut egui::Ui,
    row: &UnifiedDiffRow,
    hp: &HighlightedPatch,
    palette: &DiffPalette,
    working_target: Option<&WorkingFileTarget>,
    selected_lines: &mut BTreeMap<usize, BTreeSet<usize>>,
    wrap_lines: bool,
    mono_size: f32,
    row_h: f32,
    query_lower: &str,
    action: &mut Option<DiffAction>,
) {
    match row {
        UnifiedDiffRow::HunkHeader { hunk_idx } => {
            if let Some(hunk) = hp.patch.hunks.get(*hunk_idx) {
                render_hunk_header(
                    ui,
                    &hp.patch.path,
                    *hunk_idx,
                    hunk,
                    palette,
                    working_target,
                    selected_lines,
                    row_h,
                    action,
                );
            }
        }
        UnifiedDiffRow::Line { hunk_idx, line_idx } => {
            let Some(hunk) = hp.patch.hunks.get(*hunk_idx) else {
                return;
            };
            let Some(line) = hunk.lines.get(*line_idx) else {
                return;
            };
            let spans = hp
                .hunks
                .get(*hunk_idx)
                .and_then(|hs| hs.get(*line_idx))
                .map(|v| v.as_slice());
            let word_ranges = hp
                .word_highlights
                .get(*hunk_idx)
                .and_then(|wh| wh.get(*line_idx))
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            render_diff_line(
                ui,
                &hp.patch.path,
                *hunk_idx,
                *line_idx,
                hunk,
                line,
                spans,
                word_ranges,
                palette,
                working_target,
                selected_lines,
                wrap_lines,
                mono_size,
                row_h,
                query_lower,
                action,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split_row(
    ui: &mut egui::Ui,
    row: &SplitDiffRow,
    hp: &HighlightedPatch,
    palette: &DiffPalette,
    working_target: Option<&WorkingFileTarget>,
    selected_lines: &mut BTreeMap<usize, BTreeSet<usize>>,
    mono_size: f32,
    row_h: f32,
    query_lower: &str,
    action: &mut Option<DiffAction>,
) {
    match row {
        SplitDiffRow::HunkHeader { hunk_idx } => {
            if let Some(hunk) = hp.patch.hunks.get(*hunk_idx) {
                render_hunk_header(
                    ui,
                    &hp.patch.path,
                    *hunk_idx,
                    hunk,
                    palette,
                    working_target,
                    selected_lines,
                    row_h,
                    action,
                );
            }
        }
        SplitDiffRow::LinePair {
            hunk_idx,
            left,
            right,
        } => {
            let total_w = ui.available_width();
            let col_w = ((total_w - 8.0) * 0.5).max(120.0);
            ui.horizontal(|ui| {
                ui.set_height(row_h);
                ui.spacing_mut().item_spacing.x = 4.0;
                render_split_side(
                    ui,
                    col_w,
                    *hunk_idx,
                    left.as_ref(),
                    hp,
                    palette,
                    mono_size,
                    row_h,
                    query_lower,
                );
                render_split_side(
                    ui,
                    col_w,
                    *hunk_idx,
                    right.as_ref(),
                    hp,
                    palette,
                    mono_size,
                    row_h,
                    query_lower,
                );
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split_side(
    ui: &mut egui::Ui,
    width: f32,
    hunk_idx: usize,
    side: Option<&SplitSide>,
    hp: &HighlightedPatch,
    palette: &DiffPalette,
    mono_size: f32,
    row_h: f32,
    query_lower: &str,
) {
    let Some(s) = side else {
        egui::Frame::default()
            .fill(palette.filler_bg)
            .show(ui, |ui| {
                ui.set_width(width);
                ui.set_height(row_h);
            });
        return;
    };

    let line = &hp.patch.hunks[hunk_idx].lines[s.line_idx];
    let spans = hp
        .hunks
        .get(hunk_idx)
        .and_then(|hs| hs.get(s.line_idx))
        .map(|v| v.as_slice());
    let word_ranges = hp
        .word_highlights
        .get(hunk_idx)
        .and_then(|wh| wh.get(s.line_idx))
        .map(|v| v.as_slice())
        .unwrap_or(&[]);

    let (bg, gutter, gutter_fg) = match s.origin {
        LineOrigin::Addition => (Some(palette.addition_bg), "+", palette.addition_gutter),
        LineOrigin::Deletion => (Some(palette.deletion_bg), "-", palette.deletion_gutter),
        _ => (None, " ", palette.context_fg),
    };

    let mut frame = egui::Frame::default().inner_margin(egui::Margin::symmetric(3, 0));
    if let Some(bg_c) = bg {
        frame = frame.fill(bg_c);
    }

    frame.show(ui, |ui| {
        ui.set_width(width);
        ui.set_height(row_h);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let num = s
                .lineno
                .map(|n| format!("{:>4} ", n))
                .unwrap_or_else(|| "     ".to_string());
            ui.label(
                egui::RichText::new(num)
                    .monospace()
                    .size((mono_size - 1.5).max(9.0))
                    .color(palette.line_no_fg),
            );
            ui.label(
                egui::RichText::new(format!("{} ", gutter))
                    .monospace()
                    .size((mono_size - 1.0).max(9.5))
                    .strong()
                    .color(gutter_fg),
            );
            let job = build_line_layout_job(
                line,
                spans,
                s.origin,
                word_ranges,
                query_lower,
                mono_size,
                palette,
                false,
            );
            ui.add(egui::Label::new(job).truncate());
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_file_header(
    ui: &mut egui::Ui,
    hp: &HighlightedPatch,
    palette: &DiffPalette,
    working_target: Option<&WorkingFileTarget>,
    can_open_in_editor: bool,
    diff_mode: &mut DiffViewMode,
    search_query: &mut String,
    search_match_idx: &mut usize,
    hunk_cursor: &mut usize,
    scroll_target_row: &mut Option<usize>,
    action: &mut Option<DiffAction>,
) {
    let patch = &hp.patch;
    egui::Frame::default()
        .fill(palette.file_header_bg)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .corner_radius(egui::CornerRadius::same(3))
        .show(ui, |ui| {
            crate::ui::right_left_row(
                ui,
                0.0,
                |ui| {
                    ui.selectable_value(diff_mode, DiffViewMode::Split, "Split");
                    ui.selectable_value(diff_mode, DiffViewMode::Unified, "Unified");
                    ui.separator();

                    if patch.is_binary {
                        ui.label(
                            egui::RichText::new("binary")
                                .size(10.5)
                                .color(palette.binary_fg),
                        );
                    } else {
                        if patch.stats.deletions > 0 {
                            ui.label(
                                egui::RichText::new(format!("-{}", patch.stats.deletions))
                                    .monospace()
                                    .size(11.0)
                                    .color(palette.deletion_gutter),
                            );
                        }
                        if patch.stats.additions > 0 {
                            ui.label(
                                egui::RichText::new(format!("+{}", patch.stats.additions))
                                    .monospace()
                                    .size(11.0)
                                    .color(palette.addition_gutter),
                            );
                        }
                    }
                },
                |ui| {
                    if let Some(target) = working_target {
                        let badge = if patch.status == DiffStatus::Conflicted {
                            ("CONFLICT", egui::Color32::from_rgb(245, 90, 200))
                        } else if target.staged {
                            ("STAGED", egui::Color32::from_rgb(90, 170, 245))
                        } else if target.is_untracked {
                            ("UNTRACKED", egui::Color32::from_rgb(95, 205, 165))
                        } else {
                            ("UNSTAGED", egui::Color32::from_rgb(225, 185, 80))
                        };
                        ui.label(
                            egui::RichText::new(badge.0)
                                .monospace()
                                .strong()
                                .size(10.0)
                                .color(badge.1),
                        );
                    }
                    ui.add(
                        egui::Label::new(egui::RichText::new(&patch.path).strong().size(12.5))
                            .truncate(),
                    )
                    .on_hover_text(&patch.path);
                },
            );

            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(target) = working_target {
                    if patch.status == DiffStatus::Conflicted {
                        if ui.small_button("Use Ours").clicked() {
                            *action = Some(DiffAction::ResolveConflict(
                                target.path.clone(),
                                ConflictSide::Ours,
                            ));
                        }
                        if ui.small_button("Use Theirs").clicked() {
                            *action = Some(DiffAction::ResolveConflict(
                                target.path.clone(),
                                ConflictSide::Theirs,
                            ));
                        }
                        if ui.small_button("Mark Resolved").clicked() {
                            *action = Some(DiffAction::StageFile(target.path.clone()));
                        }
                    } else if target.staged {
                        if ui.small_button("Unstage File").clicked() {
                            *action = Some(DiffAction::UnstageFile(target.path.clone()));
                        }
                    } else {
                        if ui.small_button("Stage File").clicked() {
                            *action = Some(DiffAction::StageFile(target.path.clone()));
                        }
                        if ui.small_button("Discard").clicked() {
                            *action = Some(DiffAction::DiscardFile(
                                target.path.clone(),
                                target.is_untracked,
                            ));
                        }
                    }
                    ui.separator();
                }

                if ui.small_button("Copy").on_hover_text("Copy file path").clicked() {
                    ui.ctx().copy_text(patch.path.clone());
                }
                if !patch.hunks.is_empty()
                    && ui
                        .small_button("Copy Patch")
                        .on_hover_text("Copy unified diff patch to clipboard")
                        .clicked()
                {
                    let patch_text = format_unified_patch_text(patch);
                    ui.ctx().copy_text(patch_text);
                    *action = Some(DiffAction::CopyPatchText);
                }
                if can_open_in_editor
                    && ui
                        .small_button("Open File")
                        .on_hover_text("Open working copy in $VISUAL / $EDITOR / OS default")
                        .clicked()
                {
                    *action = Some(DiffAction::OpenInEditor(patch.path.clone()));
                }
            });

            if !patch.is_binary && !patch.hunks.is_empty() {
                ui.add_space(3.0);
                render_diff_nav_bar(
                    ui,
                    hp,
                    *diff_mode,
                    search_query,
                    search_match_idx,
                    hunk_cursor,
                    scroll_target_row,
                );
            }
        });
}

fn render_diff_nav_bar(
    ui: &mut egui::Ui,
    hp: &HighlightedPatch,
    diff_mode: DiffViewMode,
    search_query: &mut String,
    search_match_idx: &mut usize,
    hunk_cursor: &mut usize,
    scroll_target_row: &mut Option<usize>,
) {
    let hunk_rows = collect_hunk_row_indices(hp, diff_mode);
    let query_lower = search_query.trim().to_ascii_lowercase();
    let match_rows = if query_lower.is_empty() {
        Vec::new()
    } else {
        collect_search_match_rows(hp, diff_mode, &query_lower)
    };
    if !match_rows.is_empty() && *search_match_idx >= match_rows.len() {
        *search_match_idx = 0;
    }
    if !hunk_rows.is_empty() && *hunk_cursor >= hunk_rows.len() {
        *hunk_cursor = 0;
    }

    ui.horizontal_wrapped(|ui| {
        if !hunk_rows.is_empty() {
            if ui.small_button("▲ Hunk").on_hover_text("Jump to previous hunk").clicked() {
                *hunk_cursor = if *hunk_cursor == 0 {
                    hunk_rows.len() - 1
                } else {
                    *hunk_cursor - 1
                };
                *scroll_target_row = Some(hunk_rows[*hunk_cursor]);
            }
            if ui.small_button("▼ Hunk").on_hover_text("Jump to next hunk").clicked() {
                *hunk_cursor = (*hunk_cursor + 1) % hunk_rows.len();
                *scroll_target_row = Some(hunk_rows[*hunk_cursor]);
            }
            ui.label(
                egui::RichText::new(format!("{}/{} hunks", *hunk_cursor + 1, hunk_rows.len()))
                    .small()
                    .weak(),
            );
            ui.separator();
        }

        ui.label(egui::RichText::new("Find:").small().weak());
        let resp = ui.add(
            egui::TextEdit::singleline(search_query)
                .hint_text("Search inside diff…")
                .desired_width(160.0),
        );
        if resp.changed() {
            *search_match_idx = 0;
        }
        if !search_query.is_empty() {
            if ui.small_button("✕").clicked() {
                search_query.clear();
                *search_match_idx = 0;
            }
            if !match_rows.is_empty() {
                let f3_prev = ui.input(|i| i.key_pressed(egui::Key::F3) && i.modifiers.shift);
                let f3_next = ui.input(|i| i.key_pressed(egui::Key::F3) && !i.modifiers.shift);
                if ui.small_button("◀").clicked() || f3_prev {
                    *search_match_idx = if *search_match_idx == 0 {
                        match_rows.len() - 1
                    } else {
                        *search_match_idx - 1
                    };
                    *scroll_target_row = Some(match_rows[*search_match_idx]);
                }
                if ui.small_button("▶").clicked()
                    || f3_next
                    || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                {
                    *search_match_idx = (*search_match_idx + 1) % match_rows.len();
                    *scroll_target_row = Some(match_rows[*search_match_idx]);
                }
                ui.label(
                    egui::RichText::new(format!("{}/{}", *search_match_idx + 1, match_rows.len()))
                        .small()
                        .weak(),
                );
            } else {
                ui.label(egui::RichText::new("0 matches").small().weak());
            }
        }
    });
}

fn collect_hunk_row_indices(hp: &HighlightedPatch, mode: DiffViewMode) -> Vec<usize> {
    match mode {
        DiffViewMode::Unified => hp
            .unified_rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| matches!(r, UnifiedDiffRow::HunkHeader { .. }).then_some(i))
            .collect(),
        DiffViewMode::Split => hp
            .split_rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| matches!(r, SplitDiffRow::HunkHeader { .. }).then_some(i))
            .collect(),
    }
}

fn collect_search_match_rows(
    hp: &HighlightedPatch,
    mode: DiffViewMode,
    query_lower: &str,
) -> Vec<usize> {
    let mut rows = Vec::new();
    match mode {
        DiffViewMode::Unified => {
            for (idx, row) in hp.unified_rows.iter().enumerate() {
                if let UnifiedDiffRow::Line { hunk_idx, line_idx } = row {
                    if let Some(line) = hp.patch.hunks.get(*hunk_idx).and_then(|h| h.lines.get(*line_idx)) {
                        if line.content.to_ascii_lowercase().contains(query_lower) {
                            rows.push(idx);
                        }
                    }
                }
            }
        }
        DiffViewMode::Split => {
            for (idx, row) in hp.split_rows.iter().enumerate() {
                if let SplitDiffRow::LinePair { hunk_idx, left, right } = row {
                    let hit = [left.as_ref(), right.as_ref()].iter().flatten().any(|side| {
                        hp.patch
                            .hunks
                            .get(*hunk_idx)
                            .and_then(|h| h.lines.get(side.line_idx))
                            .is_some_and(|l| l.content.to_ascii_lowercase().contains(query_lower))
                    });
                    if hit {
                        rows.push(idx);
                    }
                }
            }
        }
    }
    rows
}

fn format_unified_patch_text(patch: &Patch) -> String {
    let mut out = format!("--- a/{}\n+++ b/{}\n", patch.path, patch.path);
    for h in &patch.hunks {
        out.push_str(&h.header);
        if !h.header.ends_with('\n') {
            out.push('\n');
        }
        for line in &h.lines {
            out.push(line.origin.char());
            out.push_str(&line.content);
            if !line.content.ends_with('\n') {
                out.push('\n');
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_hunk_header(
    ui: &mut egui::Ui,
    path: &str,
    hunk_idx: usize,
    hunk: &Hunk,
    palette: &DiffPalette,
    working_target: Option<&WorkingFileTarget>,
    selected_lines: &mut BTreeMap<usize, BTreeSet<usize>>,
    row_h: f32,
    action: &mut Option<DiffAction>,
) {
    let header_text = hunk.header.trim_end();
    egui::Frame::default()
        .fill(palette.hunk_header_bg)
        .inner_margin(egui::Margin::symmetric(8, 1))
        .show(ui, |ui| {
            crate::ui::right_left_row(
                ui,
                row_h,
                |ui| {
                    if let Some(target) = working_target {
                        if !target.is_untracked {
                            let selected_count =
                                selected_lines.get(&hunk_idx).map_or(0, BTreeSet::len);
                            if target.staged {
                                if ui.small_button("Unstage Hunk").clicked() {
                                    *action = Some(DiffAction::UnstageHunk(
                                        path.to_string(),
                                        hunk.clone(),
                                    ));
                                }
                                if selected_count > 0 {
                                    if ui.small_button("Clear").clicked() {
                                        selected_lines.remove(&hunk_idx);
                                    } else if ui
                                        .small_button(format!("Unstage Lines ({})", selected_count))
                                        .clicked()
                                    {
                                        if let Some(sel) = selected_lines.get(&hunk_idx) {
                                            *action = Some(DiffAction::UnstageLines(
                                                path.to_string(),
                                                hunk.clone(),
                                                sel.clone(),
                                            ));
                                        }
                                    }
                                }
                            } else {
                                if ui.small_button("Discard Hunk").clicked() {
                                    *action = Some(DiffAction::DiscardHunk(
                                        path.to_string(),
                                        hunk.clone(),
                                    ));
                                }
                                if ui.small_button("Stage Hunk").clicked() {
                                    *action = Some(DiffAction::StageHunk(
                                        path.to_string(),
                                        hunk.clone(),
                                    ));
                                }
                                if selected_count > 0 {
                                    if ui.small_button("Clear").clicked() {
                                        selected_lines.remove(&hunk_idx);
                                    } else {
                                        if ui
                                            .small_button(format!(
                                                "Discard Lines ({})",
                                                selected_count
                                            ))
                                            .clicked()
                                        {
                                            if let Some(sel) = selected_lines.get(&hunk_idx) {
                                                *action = Some(DiffAction::DiscardLines(
                                                    path.to_string(),
                                                    hunk.clone(),
                                                    sel.clone(),
                                                ));
                                            }
                                        }
                                        if ui
                                            .small_button(format!(
                                                "Stage Lines ({})",
                                                selected_count
                                            ))
                                            .clicked()
                                        {
                                            if let Some(sel) = selected_lines.get(&hunk_idx) {
                                                *action = Some(DiffAction::StageLines(
                                                    path.to_string(),
                                                    hunk.clone(),
                                                    sel.clone(),
                                                ));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                },
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(header_text)
                                .monospace()
                                .size(10.5)
                                .color(palette.hunk_header_fg),
                        )
                        .truncate(),
                    );
                },
            );
        });
}

#[allow(clippy::too_many_arguments)]
fn render_diff_line(
    ui: &mut egui::Ui,
    path: &str,
    hunk_idx: usize,
    line_idx: usize,
    hunk: &Hunk,
    line: &PatchLine,
    spans: Option<&[StyledSpan]>,
    word_ranges: &[Range<usize>],
    palette: &DiffPalette,
    working_target: Option<&WorkingFileTarget>,
    selected_lines: &mut BTreeMap<usize, BTreeSet<usize>>,
    wrap_lines: bool,
    mono_size: f32,
    row_h: f32,
    query_lower: &str,
    action: &mut Option<DiffAction>,
) {
    let is_changed = matches!(line.origin, LineOrigin::Addition | LineOrigin::Deletion);
    let can_select_lines = working_target.is_some_and(|t| !t.is_untracked) && is_changed;
    let is_selected = can_select_lines
        && selected_lines
            .get(&hunk_idx)
            .is_some_and(|s| s.contains(&line_idx));

    let (bg_color, gutter_char, gutter_color) = match line.origin {
        LineOrigin::Addition => (Some(palette.addition_bg), "+", palette.addition_gutter),
        LineOrigin::Deletion => (Some(palette.deletion_bg), "-", palette.deletion_gutter),
        _ => (None, " ", palette.context_fg),
    };

    let mut frame = egui::Frame::default().inner_margin(egui::Margin::symmetric(4, 0));
    if is_selected {
        frame = frame.fill(egui::Color32::from_rgb(44, 72, 118));
    } else if let Some(bg) = bg_color {
        frame = frame.fill(bg);
    }

    let line_resp = frame
        .show(ui, |ui| {
            if !wrap_lines {
                ui.set_min_height(row_h);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                if let Some(target) = working_target.filter(|t| !t.is_untracked) {
                    if is_changed {
                        let mark = if is_selected { "☑ " } else { "☐ " };
                        let mark_color = if is_selected {
                            egui::Color32::from_rgb(90, 175, 250)
                        } else {
                            palette.line_no_fg
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(mark)
                                        .monospace()
                                        .size((mono_size - 1.5).max(9.0))
                                        .color(mark_color),
                                )
                                .frame(false),
                            )
                            .on_hover_text(if target.staged {
                                "Select line to unstage"
                            } else {
                                "Select line to stage or discard"
                            })
                            .clicked()
                        {
                            let entry = selected_lines.entry(hunk_idx).or_default();
                            if !entry.insert(line_idx) {
                                entry.remove(&line_idx);
                            }
                        }
                    } else {
                        ui.label(
                            egui::RichText::new("  ")
                                .monospace()
                                .size((mono_size - 1.5).max(9.0)),
                        );
                    }
                }

                let old_no = line
                    .old_lineno
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());
                let new_no = line
                    .new_lineno
                    .map(|n| format!("{:>4}", n))
                    .unwrap_or_else(|| "    ".to_string());

                ui.label(
                    egui::RichText::new(format!("{} {} ", old_no, new_no))
                        .monospace()
                        .size((mono_size - 1.5).max(9.0))
                        .color(palette.line_no_fg),
                );
                ui.label(
                    egui::RichText::new(format!("{} ", gutter_char))
                        .monospace()
                        .size((mono_size - 0.5).max(10.0))
                        .strong()
                        .color(gutter_color),
                );

                let job = build_line_layout_job(
                    line,
                    spans,
                    line.origin,
                    word_ranges,
                    query_lower,
                    mono_size,
                    palette,
                    wrap_lines,
                );
                ui.label(job);
            });
        })
        .response;

    if can_select_lines {
        if let Some(target) = working_target {
            line_resp.context_menu(|ui| {
                let mut single = BTreeSet::new();
                single.insert(line_idx);
                if target.staged {
                    if ui.button("Unstage this line").clicked() {
                        *action = Some(DiffAction::UnstageLines(
                            path.to_string(),
                            hunk.clone(),
                            single,
                        ));
                        ui.close();
                    }
                } else {
                    if ui.button("Stage this line").clicked() {
                        *action = Some(DiffAction::StageLines(
                            path.to_string(),
                            hunk.clone(),
                            single.clone(),
                        ));
                        ui.close();
                    }
                    if ui.button("Discard this line").clicked() {
                        *action = Some(DiffAction::DiscardLines(
                            path.to_string(),
                            hunk.clone(),
                            single,
                        ));
                        ui.close();
                    }
                }
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_line_layout_job(
    line: &PatchLine,
    spans: Option<&[StyledSpan]>,
    origin: LineOrigin,
    word_ranges: &[Range<usize>],
    query_lower: &str,
    mono_size: f32,
    palette: &DiffPalette,
    wrap_lines: bool,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    if !wrap_lines {
        job.wrap.max_width = f32::INFINITY;
    }
    let font_id = egui::FontId::monospace(mono_size);
    let trimmed = line.content.trim_end_matches(['\n', '\r']);
    let search_ranges = find_ascii_ci_ranges(trimmed, query_lower);

    let word_bg = match origin {
        LineOrigin::Addition => Some(palette.addition_word_bg),
        LineOrigin::Deletion => Some(palette.deletion_word_bg),
        _ => None,
    };

    if let Some(styled) = spans.filter(|s| !s.is_empty()) {
        let mut cursor = 0usize;
        for span in styled {
            let clean = span.text.trim_end_matches(['\n', '\r']);
            if clean.is_empty() {
                continue;
            }
            let fg = if span.bold {
                span.fg.gamma_multiply(1.12)
            } else {
                span.fg
            };
            append_highlighted_segment(
                &mut job,
                clean,
                cursor,
                &font_id,
                fg,
                span.italic,
                span.underline,
                word_ranges,
                word_bg,
                &search_ranges,
                palette.search_match_bg,
            );
            cursor += clean.len();
        }
    } else {
        let fg = match origin {
            LineOrigin::Addition => palette.addition_gutter,
            LineOrigin::Deletion => palette.deletion_gutter,
            _ => palette.context_fg,
        };
        append_highlighted_segment(
            &mut job,
            trimmed,
            0,
            &font_id,
            fg,
            false,
            false,
            word_ranges,
            word_bg,
            &search_ranges,
            palette.search_match_bg,
        );
    }
    job
}

/// Append `text` (which sits at byte offset `base_offset` within the full line)
/// splitting at any overlapping word-diff or search-match range cleanly.
#[allow(clippy::too_many_arguments)]
fn append_highlighted_segment(
    job: &mut egui::text::LayoutJob,
    text: &str,
    base_offset: usize,
    font_id: &egui::FontId,
    fg: egui::Color32,
    italic: bool,
    underline: bool,
    word_ranges: &[Range<usize>],
    word_bg: Option<egui::Color32>,
    search_ranges: &[Range<usize>],
    search_bg: egui::Color32,
) {
    let seg_end = base_offset + text.len();
    if word_ranges.is_empty() && search_ranges.is_empty() {
        let mut fmt = egui::TextFormat::simple(font_id.clone(), fg);
        fmt.italics = italic;
        if underline {
            fmt.underline = egui::Stroke::new(1.0, fg);
        }
        job.append(text, 0.0, fmt);
        return;
    }

    let mut cuts = vec![0usize, text.len()];
    for r in word_ranges.iter().chain(search_ranges.iter()) {
        if r.start > base_offset && r.start < seg_end && text.is_char_boundary(r.start - base_offset) {
            cuts.push(r.start - base_offset);
        }
        if r.end > base_offset && r.end < seg_end && text.is_char_boundary(r.end - base_offset) {
            cuts.push(r.end - base_offset);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();

    for win in cuts.windows(2) {
        let (a, b) = (win[0], win[1]);
        if a == b {
            continue;
        }
        let abs_a = base_offset + a;
        let abs_b = base_offset + b;
        let in_search = search_ranges.iter().any(|r| abs_a < r.end && abs_b > r.start);
        let in_word = word_ranges.iter().any(|r| abs_a < r.end && abs_b > r.start);

        let mut fmt = egui::TextFormat::simple(font_id.clone(), fg);
        fmt.italics = italic;
        if underline {
            fmt.underline = egui::Stroke::new(1.0, fg);
        }
        if in_search {
            fmt.background = search_bg;
        } else if in_word {
            if let Some(wb) = word_bg {
                fmt.background = wb;
            }
        }
        job.append(&text[a..b], 0.0, fmt);
    }
}

fn find_ascii_ci_ranges(text: &str, query_lower: &str) -> Vec<Range<usize>> {
    if query_lower.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let hay = text.to_ascii_lowercase();
    if hay.len() != text.len() {
        // Fallback safely without mismatched byte offsets on non-ASCII case folding.
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while let Some(pos) = hay[start..].find(query_lower) {
        let s = start + pos;
        let e = s + query_lower.len();
        if text.is_char_boundary(s) && text.is_char_boundary(e) {
            out.push(s..e);
        }
        start = e;
    }
    out
}

fn render_empty(ui: &mut egui::Ui, message: &str) {
    ui.centered_and_justified(|ui| {
        ui.label(
            egui::RichText::new(message)
                .italics()
                .color(egui::Color32::from_rgb(125, 130, 148)),
        );
    });
}
