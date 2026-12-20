// BM::GitClient — Repository Insights & Activity Visualization
//
// Displays weekly commit sparkline bars and contributor stats computed from loaded history.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::app::GitClientApp;
use chrono::Utc;
use std::collections::HashMap;

const WEEKS_SHOWN: usize = 16;

#[derive(Default)]
pub struct InsightsDialog {
    pub open: bool,
}

#[derive(Clone)]
struct AuthorStats {
    name: String,
    commits: usize,
    latest_ts: i64,
}

impl InsightsDialog {
    pub fn show(&mut self, app: &GitClientApp, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        if crate::dialogs::close_on_escape(ctx) {
            self.open = false;
            return;
        }
        let Some(tab) = app.active_tab() else {
            self.open = false;
            return;
        };

        let mut still_open = self.open;
        let mut close_clicked = false;
        let snap = &tab.snapshot;

        // Compute summary metrics from cached commits (fast, zero blocking libgit2 walk).
        let now_ts = Utc::now().timestamp();
        let week_secs = 7 * 86_400i64;
        let mut weekly_counts = [0usize; WEEKS_SHOWN];
        let mut authors_map: HashMap<String, AuthorStats> = HashMap::new();
        let mut merge_count = 0usize;

        for commit in &snap.commits {
            if commit.is_merge() {
                merge_count += 1;
            }
            let ts = commit.author().time.timestamp();
            let age_weeks = ((now_ts - ts).max(0) / week_secs) as usize;
            if age_weeks < WEEKS_SHOWN {
                weekly_counts[WEEKS_SHOWN - 1 - age_weeks] += 1;
            }
            let author_name = commit.author().name.clone();
            authors_map
                .entry(author_name.clone())
                .and_modify(|e| {
                    e.commits += 1;
                    if ts > e.latest_ts {
                        e.latest_ts = ts;
                    }
                })
                .or_insert(AuthorStats {
                    name: author_name,
                    commits: 1,
                    latest_ts: ts,
                });
        }

        let mut contributors: Vec<AuthorStats> = authors_map.into_values().collect();
        contributors.sort_by(|a, b| {
            b.commits
                .cmp(&a.commits)
                .then_with(|| b.latest_ts.cmp(&a.latest_ts))
        });

        egui::Window::new(format!("Repository Insights — {}", tab.display_name))
            .open(&mut still_open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([640.0, 460.0])
            .show(ctx, |ui| {
                // Overview summary cards
                ui.horizontal(|ui| {
                    metric_card(ui, "Commits Loaded", &snap.commits.len().to_string());
                    metric_card(ui, "Branches", &snap.local_branches.len().to_string());
                    metric_card(ui, "Tags", &snap.tags.len().to_string());
                    metric_card(ui, "Contributors", &contributors.len().to_string());
                    metric_card(ui, "Merge Commits", &merge_count.to_string());
                });

                ui.add_space(10.0);
                ui.heading(format!("Weekly Commit Activity (Last {} Weeks)", WEEKS_SHOWN));
                ui.add_space(4.0);

                // Bar chart via egui Painter
                let chart_h = 110.0;
                let chart_w = ui.available_width().max(260.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(chart_w, chart_h), egui::Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 4.0, ui.visuals().faint_bg_color);

                let max_count = (*weekly_counts.iter().max().unwrap_or(&1)).max(1) as f32;
                let pad_x = 12.0;
                let pad_y = 14.0;
                let inner = rect.shrink2(egui::vec2(pad_x, pad_y));
                let slot_w = inner.width() / WEEKS_SHOWN as f32;
                let bar_w = (slot_w - 6.0).max(4.0);
                let bar_color = egui::Color32::from_rgb(88, 166, 255);

                for (i, &count) in weekly_counts.iter().enumerate() {
                    let frac = (count as f32) / max_count;
                    let bh = (inner.height() * frac).max(if count > 0 { 3.0 } else { 1.0 });
                    let left = inner.left() + i as f32 * slot_w + (slot_w - bar_w) * 0.5;
                    let bar_rect = egui::Rect::from_min_max(
                        egui::pos2(left, inner.bottom() - bh),
                        egui::pos2(left + bar_w, inner.bottom()),
                    );
                    let fill = if count == 0 {
                        ui.visuals().widgets.noninteractive.bg_stroke.color
                    } else {
                        bar_color
                    };
                    painter.rect_filled(bar_rect, 2.0, fill);
                    if count > 0 {
                        painter.text(
                            egui::pos2(bar_rect.center().x, bar_rect.top() - 2.0),
                            egui::Align2::CENTER_BOTTOM,
                            count.to_string(),
                            egui::FontId::proportional(9.5),
                            ui.visuals().text_color(),
                        );
                    }
                }
                ui.label(
                    egui::RichText::new(format!(
                        "← {} weeks ago                                                this week →",
                        WEEKS_SHOWN - 1
                    ))
                    .small()
                    .weak(),
                );

                ui.add_space(10.0);
                ui.heading("Top Contributors");
                ui.add_space(4.0);

                let total = snap.commits.len().max(1) as f32;
                egui::ScrollArea::vertical()
                    .id_salt("insights_contrib_scroll")
                    .max_height(165.0)
                    .show(ui, |ui| {
                        for person in contributors.iter().take(30) {
                            let pct = (person.commits as f32) / total;
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [180.0, 18.0],
                                    egui::Label::new(egui::RichText::new(&person.name).strong())
                                        .truncate(),
                                );
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .desired_width(220.0)
                                        .text(format!(
                                            "{} commits ({:.0}%)",
                                            person.commits,
                                            pct * 100.0
                                        )),
                                );
                            });
                            ui.add_space(2.0);
                        }
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if snap.has_more_commits {
                        ui.weak("Note: Insights reflect loaded commits (click 'Load +500' in history for older history).");
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            close_clicked = true;
                        }
                    });
                });
            });

        self.open = still_open && !close_clicked;
    }
}

fn metric_card(ui: &mut egui::Ui, label: &str, value: &str) {
    let frame = egui::Frame::default()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .corner_radius(egui::CornerRadius::same(4));
    frame.show(ui, |ui| {
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(value).size(18.0).strong());
            ui.label(egui::RichText::new(label).small().weak());
        });
    });
}
