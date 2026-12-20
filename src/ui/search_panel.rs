// BM::GitClient — Search UI panel
//
// Provides a search bar and results panel for full-text search with click-to-jump.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::app::{GitClientApp, RepoTab};
use crate::search::{self, SearchMatchKind, SearchOptions, SearchResult};

/// Persistent search state.
pub struct SearchState {
    pub query: String,
    pub options: SearchOptions,
    pub results: Vec<SearchResult>,
    pub search_active: bool,
    pub search_mode: SearchMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Commits,
    WorkingTree,
}

impl Default for SearchState {
    fn default() -> Self {
        Self {
            query: String::new(),
            options: SearchOptions::default(),
            results: Vec::new(),
            search_active: false,
            search_mode: SearchMode::Commits,
        }
    }
}

/// Render the search panel.
pub fn render(app: &mut GitClientApp, ui: &mut egui::Ui) {
    let Some(tab_idx) = app.visible_tab_index() else {
        return;
    };

    let mut do_search = false;
    let mut jump_to_commit: Option<git2::Oid> = None;

    {
        let tab = &mut app.tabs[tab_idx];

        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Search").strong().size(13.0));

            let response = ui.add(
                egui::TextEdit::singleline(&mut tab.search_state.query)
                    .hint_text("Search commits, files, content…")
                    .desired_width((ui.available_width() - 220.0).max(160.0)),
            );

            ui.selectable_value(
                &mut tab.search_state.search_mode,
                SearchMode::Commits,
                "Commits",
            );
            ui.selectable_value(
                &mut tab.search_state.search_mode,
                SearchMode::WorkingTree,
                "Files",
            );

            let enter_pressed =
                response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if enter_pressed || ui.button("Find").clicked() {
                tab.search_state.search_active = true;
                do_search = true;
            }

            if ui.small_button("✕").clicked() {
                tab.show_search = false;
            }
        });

        ui.horizontal(|ui| {
            ui.checkbox(&mut tab.search_state.options.search_messages, "Messages");
            ui.checkbox(&mut tab.search_state.options.search_paths, "Paths");
            ui.checkbox(&mut tab.search_state.options.search_authors, "Authors");
            ui.checkbox(
                &mut tab.search_state.options.case_insensitive,
                "Case-insensitive",
            );
        });

        if do_search {
            perform_search(tab);
        }

        ui.separator();

        if tab.search_state.search_active && !tab.search_state.query.is_empty() {
            let result_count = tab.search_state.results.len();
            ui.label(
                egui::RichText::new(format!("{} results", result_count))
                    .size(11.0)
                    .color(egui::Color32::from_rgb(140, 145, 165)),
            );
            ui.add_space(2.0);

            egui::ScrollArea::vertical()
                .id_salt("search_results_scroll")
                .auto_shrink([false; 2])
                .show(ui, |ui| {
                    let results: Vec<SearchResult> = tab.search_state.results.clone();
                    for result in &results {
                        if render_search_result(ui, result)
                            && result.commit_id != git2::Oid::ZERO_SHA1
                        {
                            jump_to_commit = Some(result.commit_id);
                        }
                    }
                });
        } else if tab.search_state.query.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    egui::RichText::new("Type a search query and press Enter")
                        .italics()
                        .color(egui::Color32::from_rgb(125, 130, 148)),
                );
            });
        }
    }

    if let Some(oid) = jump_to_commit {
        app.select_commit(oid);
    }
}

fn perform_search(tab: &mut RepoTab) {
    match tab.search_state.search_mode {
        SearchMode::Commits => {
            tab.search_state.options.query = tab.search_state.query.clone();
            tab.search_state.results = search::search(
                tab.repo.inner(),
                &tab.snapshot.commits,
                &tab.search_state.options,
            );
        }
        SearchMode::WorkingTree => {
            let matches = search::search_working_tree(
                tab.repo.inner(),
                &tab.search_state.query,
                tab.search_state.options.case_insensitive,
                200,
            );
            tab.search_state.results = matches
                .iter()
                .map(|m| SearchResult {
                    commit_id: git2::Oid::ZERO_SHA1,
                    short_id: String::new(),
                    summary: String::new(),
                    kind: SearchMatchKind::FileContent {
                        line_number: m.line_number,
                        line_preview: m.line_content.clone(),
                    },
                    matched_text: m.line_content.clone(),
                    file_path: Some(m.file_path.clone()),
                })
                .collect();
        }
    }
}

fn render_search_result(ui: &mut egui::Ui, result: &SearchResult) -> bool {
    let frame = egui::Frame::default()
        .fill(ui.visuals().faint_bg_color)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .corner_radius(egui::CornerRadius::same(3));

    let resp = frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let kind_badge = match &result.kind {
                    SearchMatchKind::CommitMessage => "MSG",
                    SearchMatchKind::FilePath => "PATH",
                    SearchMatchKind::FileContent { .. } => "CODE",
                    SearchMatchKind::Author => "AUTH",
                };
                ui.label(
                    egui::RichText::new(kind_badge)
                        .monospace()
                        .strong()
                        .size(9.5)
                        .color(egui::Color32::from_rgb(130, 175, 235)),
                );

                ui.vertical(|ui| {
                    if !result.short_id.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&result.short_id)
                                    .monospace()
                                    .size(10.0)
                                    .color(egui::Color32::from_rgb(175, 145, 225)),
                            );
                            ui.label(
                                egui::RichText::new(&result.summary)
                                    .size(10.5)
                                    .color(egui::Color32::from_rgb(180, 185, 200)),
                            );
                        });
                    }

                    if let Some(ref path) = result.file_path {
                        ui.label(
                            egui::RichText::new(path)
                                .monospace()
                                .size(10.0)
                                .color(egui::Color32::from_rgb(100, 165, 240)),
                        );
                    }

                    match &result.kind {
                        SearchMatchKind::FileContent {
                            line_number,
                            line_preview,
                        } => {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("L{}", line_number))
                                        .monospace()
                                        .size(9.5)
                                        .color(egui::Color32::from_rgb(120, 125, 140)),
                                );
                                ui.label(
                                    egui::RichText::new(line_preview.trim())
                                        .monospace()
                                        .size(10.0),
                                );
                            });
                        }
                        _ => {
                            ui.label(egui::RichText::new(&result.matched_text).size(10.0));
                        }
                    }
                });
            });
        })
        .response
        .interact(egui::Sense::click());

    ui.add_space(2.0);
    resp.clicked()
}
