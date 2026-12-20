// BM::GitClient — Interactive Rebase Commit Reordering UI
//
// Provides a drag-and-drop / button interface for reordering, rewording, squashing,
// and dropping commits during interactive rebase operations.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::app::GitClientApp;
use crate::git::commit::Commit;
use crate::git::rebase::{Rebase, RebaseOperationType, RebasePlanEntry};

/// Rebase action for each commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Reword => "reword",
            Self::Squash => "squash",
            Self::Fixup => "fixup",
            Self::Drop => "drop",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            Self::Pick => "p",
            Self::Reword => "r",
            Self::Squash => "s",
            Self::Fixup => "f",
            Self::Drop => "d",
        }
    }

    pub fn color(&self) -> egui::Color32 {
        match self {
            Self::Pick => egui::Color32::from_rgb(80, 200, 110),
            Self::Reword => egui::Color32::from_rgb(225, 185, 80),
            Self::Squash => egui::Color32::from_rgb(230, 145, 75),
            Self::Fixup => egui::Color32::from_rgb(185, 130, 235),
            Self::Drop => egui::Color32::from_rgb(235, 90, 90),
        }
    }

    pub fn to_op_type(self) -> RebaseOperationType {
        match self {
            Self::Pick => RebaseOperationType::Pick,
            Self::Reword => RebaseOperationType::Reword,
            Self::Squash => RebaseOperationType::Squash,
            Self::Fixup => RebaseOperationType::Fixup,
            Self::Drop => RebaseOperationType::Drop,
        }
    }

    pub fn all() -> &'static [RebaseAction] {
        &[
            Self::Pick,
            Self::Reword,
            Self::Squash,
            Self::Fixup,
            Self::Drop,
        ]
    }
}

/// A commit entry in the reorder list.
#[derive(Debug, Clone)]
pub struct ReorderEntry {
    pub commit_id: git2::Oid,
    pub short_id: String,
    pub summary: String,
    pub new_message: String,
    pub author: String,
    pub action: RebaseAction,
}

/// State for the reorder/interactive-rebase panel.
pub struct ReorderState {
    pub active: bool,
    pub entries: Vec<ReorderEntry>,
    pub dragging: Option<usize>,
    pub drag_target: Option<usize>,
    pub error: Option<String>,
    pub onto_oid: Option<git2::Oid>,
    pub onto_commit: Option<String>,
    pub num_commits: usize,
}

impl Default for ReorderState {
    fn default() -> Self {
        Self {
            active: false,
            entries: Vec::new(),
            dragging: None,
            drag_target: None,
            error: None,
            onto_oid: None,
            onto_commit: None,
            num_commits: 10,
        }
    }
}

impl ReorderState {
    /// Initialize the reorder state from recent commits (stopping before any root/merge).
    pub fn start(&mut self, commits: &[Commit], count: usize) {
        let mut linear = Vec::new();
        for c in commits.iter().take(count) {
            if c.parent_count() != 1 {
                break;
            }
            linear.push(c);
        }

        if linear.is_empty() {
            self.error = Some("No linear non-merge commits available to rebase".to_string());
            self.entries.clear();
            self.onto_oid = None;
            self.onto_commit = None;
            self.active = true;
            return;
        }

        let base_oid = linear.last().and_then(|c| c.parent_ids().first().copied());
        self.onto_oid = base_oid;
        self.onto_commit = base_oid.map(|o| {
            let s = o.to_string();
            s[..7.min(s.len())].to_string()
        });

        self.entries = linear
            .into_iter()
            .rev()
            .map(|c| ReorderEntry {
                commit_id: c.id(),
                short_id: c.short_id(),
                summary: c.summary().to_string(),
                new_message: c.message().trim_end().to_string(),
                author: c.author().name.clone(),
                action: RebaseAction::Pick,
            })
            .collect();

        self.active = true;
        self.dragging = None;
        self.drag_target = None;
        self.error = None;
    }

    /// Move an entry from one position to another.
    pub fn move_entry(&mut self, from: usize, to: usize) {
        if from < self.entries.len() && to < self.entries.len() && from != to {
            let entry = self.entries.remove(from);
            self.entries.insert(to, entry);
        }
    }

    /// Generate the rebase todo text.
    pub fn generate_todo(&self) -> String {
        self.entries
            .iter()
            .map(|e| format!("{} {} {}", e.action.label(), e.short_id, e.summary))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Render the interactive rebase reorder panel.
pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };
    if !app.tabs[tab_idx].reorder_state.active {
        return;
    }

    let mut apply_rebase = false;
    {
        let reorder_state = &mut app.tabs[tab_idx].reorder_state;

        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new("Interactive Rebase").size(14.0));
            if let Some(ref onto) = reorder_state.onto_commit {
                ui.label(
                    egui::RichText::new(format!("onto {}", onto))
                        .monospace()
                        .size(11.0)
                        .color(egui::Color32::from_rgb(140, 145, 165)),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for action in RebaseAction::all().iter().rev() {
                    ui.label(
                        egui::RichText::new(format!(
                            "[{}] {}",
                            action.short_label(),
                            action.label()
                        ))
                        .monospace()
                        .size(9.5)
                        .color(action.color()),
                    );
                }
            });
        });

        if let Some(ref err) = reorder_state.error {
            ui.colored_label(
                egui::Color32::from_rgb(255, 100, 100),
                format!("⚠ {}", err),
            );
        }

        ui.add_space(4.0);

        let pointer_pos = ui.ctx().pointer_interact_pos();

        egui::ScrollArea::vertical()
            .id_salt("reorder_scroll")
            .max_height(190.0)
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                let entry_count = reorder_state.entries.len();
                let mut swap: Option<(usize, usize)> = None;

                for i in 0..entry_count {
                    let short_id = reorder_state.entries[i].short_id.clone();
                    let summary = reorder_state.entries[i].summary.clone();
                    let author = reorder_state.entries[i].author.clone();
                    let current_action = reorder_state.entries[i].action;
                    let is_dragging = reorder_state.dragging == Some(i);
                    let is_target = reorder_state.drag_target == Some(i);

                    if is_target {
                        let line_rect = ui.available_rect_before_wrap();
                        ui.painter().hline(
                            line_rect.x_range(),
                            line_rect.top(),
                            egui::Stroke::new(2.0, egui::Color32::from_rgb(88, 166, 255)),
                        );
                    }

                    let frame_bg = if is_dragging {
                        egui::Color32::from_rgb(42, 60, 92)
                    } else {
                        ui.visuals().faint_bg_color
                    };

                    let frame_resp = egui::Frame::default()
                        .fill(frame_bg)
                        .inner_margin(egui::Margin::symmetric(6, 3))
                        .corner_radius(egui::CornerRadius::same(3))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(i > 0, egui::Button::new("▲").small())
                                    .clicked()
                                {
                                    swap = Some((i, i - 1));
                                }
                                if ui
                                    .add_enabled(
                                        i + 1 < entry_count,
                                        egui::Button::new("▼").small(),
                                    )
                                    .clicked()
                                {
                                    swap = Some((i, i + 1));
                                }

                                egui::ComboBox::from_id_salt(format!("rebase_action_{}", i))
                                    .selected_text(
                                        egui::RichText::new(current_action.label())
                                            .monospace()
                                            .color(current_action.color()),
                                    )
                                    .width(72.0)
                                    .show_ui(ui, |ui| {
                                        for action in RebaseAction::all() {
                                            ui.selectable_value(
                                                &mut reorder_state.entries[i].action,
                                                *action,
                                                egui::RichText::new(action.label())
                                                    .color(action.color()),
                                            );
                                        }
                                    });

                                ui.label(
                                    egui::RichText::new(&short_id)
                                        .monospace()
                                        .size(10.5)
                                        .color(egui::Color32::from_rgb(175, 145, 225)),
                                );

                                if current_action == RebaseAction::Reword {
                                    ui.add(
                                        egui::TextEdit::singleline(
                                            &mut reorder_state.entries[i].new_message,
                                        )
                                        .desired_width(260.0),
                                    );
                                } else {
                                    ui.label(egui::RichText::new(&summary).size(11.5));
                                }

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(&author)
                                                .size(10.0)
                                                .color(egui::Color32::from_rgb(125, 130, 148)),
                                        );
                                    },
                                );
                            });
                        })
                        .response;

                    if reorder_state.dragging.is_some() {
                        if let Some(pos) = pointer_pos {
                            if frame_resp.rect.contains(pos) {
                                reorder_state.drag_target = Some(i);
                            }
                        }
                    }

                    let drag_resp = frame_resp.interact(egui::Sense::drag());
                    if drag_resp.drag_started() {
                        reorder_state.dragging = Some(i);
                        reorder_state.drag_target = Some(i);
                    }
                    if drag_resp.drag_stopped() {
                        if let (Some(from), Some(to)) =
                            (reorder_state.dragging, reorder_state.drag_target)
                        {
                            swap = Some((from, to));
                        }
                        reorder_state.dragging = None;
                        reorder_state.drag_target = None;
                    }

                    ui.add_space(2.0);
                }

                if let Some((from, to)) = swap {
                    reorder_state.move_entry(from, to);
                }
            });

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            let can_apply =
                reorder_state.onto_oid.is_some() && !reorder_state.entries.is_empty();
            if ui
                .add_enabled(can_apply, egui::Button::new("Apply Rebase"))
                .clicked()
            {
                apply_rebase = true;
            }

            if ui.button("Cancel").clicked() {
                reorder_state.active = false;
                reorder_state.error = None;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Copy Todo").clicked() {
                    let todo = reorder_state.generate_todo();
                    ui.ctx().copy_text(todo);
                }
            });
        });
    }

    if apply_rebase {
        let onto = app.tabs[tab_idx].reorder_state.onto_oid.unwrap();
        let plan: Vec<RebasePlanEntry> = app.tabs[tab_idx]
            .reorder_state
            .entries
            .iter()
            .map(|e| RebasePlanEntry {
                commit_id: e.commit_id,
                action: e.action.to_op_type(),
                new_message: if e.action == RebaseAction::Reword {
                    Some(e.new_message.clone())
                } else {
                    None
                },
            })
            .collect();

        match Rebase::execute_plan(app.tabs[tab_idx].repo.inner(), onto, &plan) {
            Ok(new_tip) => {
                app.tabs[tab_idx].reorder_state.active = false;
                app.tabs[tab_idx].reorder_state.error = None;
                app.refresh_repo();
                app.select_commit(new_tip);
                let s = new_tip.to_string();
                app.set_ok(format!("Rebase complete ({})", &s[..7]));
            }
            Err(e) => {
                app.tabs[tab_idx].reorder_state.error = Some(e.to_string());
            }
        }
    }
}
