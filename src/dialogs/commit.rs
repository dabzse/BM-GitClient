// BM::GitClient — Commit dialog
// SPDX-License-Identifier: AGPL-3.0-or-later

/// Soft guideline length for the commit subject line (not strictly enforced).
pub const SUBJECT_SOFT_LIMIT: usize = 72;

/// Editable state shared between the commit dialog and inline working-tree commit box.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitDraft {
    pub summary: String,
    pub description: String,
    pub amend: bool,
    pub prefilled_from_amend: bool,
}

impl CommitDraft {
    /// Return `true` when both subject and description are blank.
    pub fn is_empty(&self) -> bool {
        self.summary.trim().is_empty() && self.description.trim().is_empty()
    }

    /// Return `true` when a non-empty commit subject has been entered.
    pub fn can_commit(&self) -> bool {
        !self.summary.trim().is_empty()
    }

    /// Reset message fields and the amend flag after a successful commit.
    pub fn clear(&mut self) {
        self.summary.clear();
        self.description.clear();
        self.amend = false;
        self.prefilled_from_amend = false;
    }

    /// Populate subject and description from an existing full Git commit message.
    pub fn set_from_message(&mut self, full: &str) {
        let (summary, description) = split_commit_message(full);
        self.summary = summary;
        self.description = description;
    }

    /// Sync draft text when the Amend checkbox is toggled.
    pub fn maybe_prefill_amend(&mut self, head_message: Option<&str>) {
        if self.amend {
            if self.is_empty() {
                if let Some(msg) = head_message {
                    self.set_from_message(msg);
                    self.prefilled_from_amend = true;
                }
            }
        } else if self.prefilled_from_amend {
            self.summary.clear();
            self.description.clear();
            self.prefilled_from_amend = false;
        }
    }

    /// Combine summary and optional description into a standard Git commit message.
    pub fn to_message(&self) -> String {
        compose_commit_message(&self.summary, &self.description)
    }
}

/// Format a Git commit message with an optional extended description separated by a blank line.
pub fn compose_commit_message(summary: &str, description: &str) -> String {
    let subj = summary
        .replace('\r', "\n")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let normalized_desc = description.replace("\r\n", "\n").replace('\r', "\n");
    let desc = normalized_desc.trim_start_matches('\n').trim_end();
    if desc.is_empty() {
        subj
    } else {
        format!("{}\n\n{}", subj, desc)
    }
}

/// Split a Git commit message into `(summary, description)` for editing.
pub fn split_commit_message(full: &str) -> (String, String) {
    let normalized = full.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_end();
    if let Some((head, rest)) = trimmed.split_once('\n') {
        let body = rest.trim_start_matches('\n').trim_end();
        (head.trim_end().to_string(), body.to_string())
    } else {
        (trimmed.to_string(), String::new())
    }
}

fn summary_count_color(char_count: usize, visuals: &egui::Visuals) -> egui::Color32 {
    if char_count == 0 {
        visuals.weak_text_color()
    } else if char_count <= SUBJECT_SOFT_LIMIT {
        egui::Color32::from_rgb(100, 200, 120)
    } else {
        egui::Color32::from_rgb(235, 165, 70)
    }
}

/// Render the commit subject box (with inline character counter) and description textarea below it.
///
/// Returns `true` when the user pressed `Ctrl+Enter` / `Cmd+Enter` inside either input.
pub fn render_commit_fields(
    ui: &mut egui::Ui,
    draft: &mut CommitDraft,
    head_message: Option<&str>,
    desc_rows: usize,
    show_amend_row: bool,
) -> bool {
    if show_amend_row {
        if ui.checkbox(&mut draft.amend, "Amend last commit").changed() {
            draft.maybe_prefill_amend(head_message);
        }
        ui.add_space(4.0);
    }

    let summary_chars = draft.summary.chars().count();
    let count_color = summary_count_color(summary_chars, ui.visuals());
    let line_h = ui.text_style_height(&egui::TextStyle::Body);
    let summary_h = (line_h * 3.0 + 10.0).max(ui.spacing().interact_size.y + 8.0);
    let summary_resp = crate::ui::right_left_row(
        ui,
        summary_h,
        |ui| {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("{}/{}", summary_chars, SUBJECT_SOFT_LIMIT))
                    .monospace()
                    .size(10.5)
                    .color(count_color),
            )
            .on_hover_text(format!(
                "{} character(s) (soft limit {}, not strictly enforced)",
                summary_chars, SUBJECT_SOFT_LIMIT
            ));
        },
        |ui| {
            let w = ui.available_width().max(1.0);
            ui.add(
                egui::TextEdit::multiline(&mut draft.summary)
                    .desired_rows(3)
                    .desired_width(w)
                    .hint_text("Commit message (summary)…"),
            )
        },
    );

    ui.add_space(5.0);

    let desc_w = (ui.available_width() - 2.0).max(1.0);
    let desc_resp = ui.add(
        egui::TextEdit::multiline(&mut draft.description)
            .desired_rows(desc_rows)
            .desired_width(desc_w)
            .hint_text("Description (optional)…\n(Ctrl+Enter to commit)"),
    );
    if summary_resp.changed() || desc_resp.changed() {
        draft.prefilled_from_amend = false;
    }

    if !draft.description.is_empty() {
        let desc_chars = draft.description.chars().count();
        crate::ui::right_left_row(
            ui,
            14.0,
            |ui| {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(format!("{} chars", desc_chars))
                        .monospace()
                        .size(10.0)
                        .weak(),
                );
            },
            |_| {},
        );
    }

    (summary_resp.has_focus() || desc_resp.has_focus())
        && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter))
}

#[derive(Default)]
pub struct CommitDialog {
    pub open: bool,
    pub draft: CommitDraft,
    pub error: Option<String>,
}

impl CommitDialog {
    /// Returns `(message, amend)` if the user confirmed the commit.
    pub fn show(&mut self, ctx: &egui::Context, head_message: Option<&str>) -> Option<(String, bool)> {
        if !self.open {
            return None;
        }
        if super::close_on_escape(ctx) {
            self.open = false;
            self.error = None;
            return None;
        }
        let mut result = None;
        let mut still_open = self.open;
        let mut close_clicked = false;
        let title = if self.draft.amend {
            "Amend Commit"
        } else {
            "Commit Changes"
        };
        egui::Window::new(title)
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(500.0)
            .show(ctx, |ui| {
                let ctrl_enter =
                    render_commit_fields(ui, &mut self.draft, head_message, 6, true);
                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 100, 100), err.as_str());
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let btn = if self.draft.amend { "Amend" } else { "Commit" };
                    let can_commit = self.draft.can_commit();
                    if ui.add_enabled(can_commit, egui::Button::new(btn)).clicked()
                        || (can_commit && ctrl_enter)
                    {
                        result = Some((self.draft.to_message(), self.draft.amend));
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });
        if !still_open || close_clicked {
            self.open = false;
            self.error = None;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_and_split_commit_message_round_trip() {
        assert_eq!(compose_commit_message("feat: add tabs", ""), "feat: add tabs");
        assert_eq!(
            compose_commit_message("  feat: add tabs\n", "\nline 1\r\nline 2\n  "),
            "feat: add tabs\n\nline 1\nline 2"
        );
        let (subj, desc) = split_commit_message("feat: add tabs\n\nline 1\nline 2\n");
        assert_eq!(subj, "feat: add tabs");
        assert_eq!(desc, "line 1\nline 2");
        assert_eq!(
            split_commit_message("single line only"),
            ("single line only".to_string(), String::new())
        );
    }

    #[test]
    fn commit_draft_prefill_and_unicode_char_count() {
        let mut draft = CommitDraft::default();
        draft.amend = true;
        draft.maybe_prefill_amend(Some("árvíztűrő tükörfúrógép\n\nbody details"));
        assert_eq!(draft.summary.chars().count(), 22);
        assert!(draft.summary.chars().count() < draft.summary.len());
        assert_eq!(draft.description, "body details");
        assert_eq!(
            draft.to_message(),
            "árvíztűrő tükörfúrógép\n\nbody details"
        );

        // Unchecking Amend clears the auto-filled message
        let mut toggle_draft = CommitDraft::default();
        toggle_draft.amend = true;
        toggle_draft.maybe_prefill_amend(Some("head subj\n\nhead body"));
        assert_eq!(toggle_draft.summary, "head subj");
        assert_eq!(toggle_draft.description, "head body");
        toggle_draft.amend = false;
        toggle_draft.maybe_prefill_amend(Some("head subj\n\nhead body"));
        assert!(toggle_draft.is_empty());

        // Does not overwrite existing text on subsequent amend toggle
        draft.summary = "custom".to_string();
        draft.prefilled_from_amend = false;
        draft.maybe_prefill_amend(Some("other"));
        assert_eq!(draft.summary, "custom");
        draft.amend = false;
        draft.maybe_prefill_amend(Some("other"));
        assert_eq!(draft.summary, "custom");
    }
}
