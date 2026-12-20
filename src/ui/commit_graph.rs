// BM::GitClient — Commit Graph Visualization
//
// Renders a continuous DAG (directed acyclic graph) visualization of commit history
// with branch lanes, smooth Bezier transitions, pass-through lines, and node badges.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::git::commit::Commit;
use git2::Oid;
use std::collections::HashSet;

/// A line passing straight through a row or entering into the commit node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneLine {
    pub lane: usize,
    pub color_index: usize,
}

/// An outgoing edge connecting a commit node down toward a parent lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphEdge {
    pub parent_lane: usize,
    pub color_index: usize,
    pub is_merge_edge: bool,
}

/// A node in the commit graph.
#[derive(Debug, Clone)]
pub struct GraphNode {
    pub commit_id: Oid,
    pub lane: usize,
    pub color_index: usize,
    pub is_merge: bool,
    /// Lanes entering from the top of the row and terminating at `lane`.
    pub incoming: Vec<LaneLine>,
    /// Active lanes passing vertically through this row without stopping here.
    pub passing: Vec<LaneLine>,
    /// Edges exiting from `lane` downward toward parent lanes.
    pub edges: Vec<GraphEdge>,
}

/// The complete graph layout for a list of commits.
#[derive(Debug, Clone, Default)]
pub struct CommitGraph {
    pub nodes: Vec<GraphNode>,
    pub max_lanes: usize,
}

/// Visually distinct, colorblind-friendly palette for branch lanes.
const LANE_COLORS: &[egui::Color32] = &[
    egui::Color32::from_rgb(88, 166, 255),  // Blue
    egui::Color32::from_rgb(63, 185, 80),   // Green
    egui::Color32::from_rgb(247, 129, 102), // Coral / Orange
    egui::Color32::from_rgb(188, 140, 255), // Purple
    egui::Color32::from_rgb(227, 179, 65),  // Amber
    egui::Color32::from_rgb(57, 211, 187),  // Teal
    egui::Color32::from_rgb(247, 120, 186), // Pink
    egui::Color32::from_rgb(121, 192, 255), // Sky
    egui::Color32::from_rgb(165, 214, 107), // Lime
    egui::Color32::from_rgb(255, 166, 87),  // Tangerine
];

/// Get the color for a lane color index.
pub fn lane_color(index: usize) -> egui::Color32 {
    LANE_COLORS[index % LANE_COLORS.len()]
}

impl CommitGraph {
    /// Build a continuous DAG graph layout from a topologically/time-ordered list of commits.
    pub fn build(commits: &[Commit]) -> Self {
        if commits.is_empty() {
            return Self::default();
        }

        let known_oids: HashSet<Oid> = commits.iter().map(|c| c.id()).collect();

        // Active lanes track (expected_commit_oid, color_index)
        let mut active_lanes: Vec<Option<(Oid, usize)>> = Vec::new();
        let mut nodes = Vec::with_capacity(commits.len());
        let mut max_lanes: usize = 1;
        let mut next_color: usize = 0;

        let allocate_lane = |lanes: &mut Vec<Option<(Oid, usize)>>| -> usize {
            if let Some(idx) = lanes.iter().position(|l| l.is_none()) {
                idx
            } else {
                lanes.push(None);
                lanes.len() - 1
            }
        };

        for commit in commits {
            let cid = commit.id();

            // Find all active lanes expecting this commit
            let mut matching_lanes: Vec<(usize, usize)> = active_lanes
                .iter()
                .enumerate()
                .filter_map(|(idx, slot)| match slot {
                    Some((oid, color)) if *oid == cid => Some((idx, *color)),
                    _ => None,
                })
                .collect();

            let (lane, color_index, incoming) = if !matching_lanes.is_empty() {
                let (primary_lane, primary_color) = matching_lanes.remove(0);
                let mut inc = vec![LaneLine {
                    lane: primary_lane,
                    color_index: primary_color,
                }];
                active_lanes[primary_lane] = None;

                // Secondary lanes that also pointed to `cid` converge here and close
                for (extra_lane, extra_color) in matching_lanes {
                    inc.push(LaneLine {
                        lane: extra_lane,
                        color_index: extra_color,
                    });
                    active_lanes[extra_lane] = None;
                }
                (primary_lane, primary_color, inc)
            } else {
                // Branch tip or root not referenced by a child in this list
                let new_lane = allocate_lane(&mut active_lanes);
                let color = next_color;
                next_color += 1;
                (new_lane, color, Vec::new())
            };

            // Every other active lane passes untouched through this row
            let passing: Vec<LaneLine> = active_lanes
                .iter()
                .enumerate()
                .filter_map(|(idx, slot)| {
                    slot.map(|(_, c)| LaneLine {
                        lane: idx,
                        color_index: c,
                    })
                })
                .collect();

            // Place parents into active_lanes and record outgoing edges
            let mut edges = Vec::new();
            let parent_ids = commit.parent_ids();

            for (p_idx, parent_id) in parent_ids.iter().enumerate() {
                // Skip allocating persistent lanes for parents outside the loaded window
                if !known_oids.contains(parent_id) {
                    continue;
                }

                // Check if another active lane already tracks this parent
                if let Some((existing_lane, existing_color)) = active_lanes
                    .iter()
                    .enumerate()
                    .find_map(|(idx, slot)| match slot {
                        Some((oid, c)) if oid == parent_id => Some((idx, *c)),
                        _ => None,
                    })
                {
                    edges.push(GraphEdge {
                        parent_lane: existing_lane,
                        color_index: if p_idx == 0 { color_index } else { existing_color },
                        is_merge_edge: p_idx > 0,
                    });
                } else if p_idx == 0 && active_lanes[lane].is_none() {
                    // First parent continues straight down in the same lane
                    active_lanes[lane] = Some((*parent_id, color_index));
                    edges.push(GraphEdge {
                        parent_lane: lane,
                        color_index,
                        is_merge_edge: false,
                    });
                } else {
                    // Fork / merge parent gets a free lane and distinct color
                    let new_lane = allocate_lane(&mut active_lanes);
                    let edge_color = next_color;
                    next_color += 1;
                    active_lanes[new_lane] = Some((*parent_id, edge_color));
                    edges.push(GraphEdge {
                        parent_lane: new_lane,
                        color_index: edge_color,
                        is_merge_edge: p_idx > 0,
                    });
                }
            }

            let active_width = active_lanes
                .iter()
                .rposition(|l| l.is_some())
                .map(|i| i + 1)
                .unwrap_or(0)
                .max(lane + 1);
            max_lanes = max_lanes.max(active_width);

            nodes.push(GraphNode {
                commit_id: cid,
                lane,
                color_index,
                is_merge: parent_ids.len() > 1,
                incoming,
                passing,
                edges,
            });
        }

        Self { nodes, max_lanes }
    }
}

/// Width of a single graph lane in pixels.
pub const LANE_WIDTH: f32 = 16.0;
/// Radius of a standard commit dot.
pub const DOT_RADIUS: f32 = 4.2;
/// Height of a single row in the commit list/graph.
pub const ROW_HEIGHT: f32 = 24.0;

/// Draw a smooth cubic Bezier curve between `(x0, y0)` and `(x1, y1)`.
fn paint_smooth_curve(
    painter: &egui::Painter,
    from: egui::Pos2,
    to: egui::Pos2,
    stroke: egui::Stroke,
) {
    if (from.x - to.x).abs() < 0.5 {
        painter.line_segment([from, to], stroke);
        return;
    }
    let mid_y = (from.y + to.y) * 0.5;
    let ctrl1 = egui::pos2(from.x, mid_y);
    let ctrl2 = egui::pos2(to.x, mid_y);
    painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [from, ctrl1, ctrl2, to],
        false,
        egui::Color32::TRANSPARENT,
        stroke,
    ));
}

/// Render the graph cell for a single commit row.
pub fn render_graph_cell(
    ui: &mut egui::Ui,
    node: &GraphNode,
    visible_lanes: usize,
    is_head: bool,
    is_selected: bool,
) -> egui::Response {
    let lanes = visible_lanes.clamp(1, 16);
    let total_width = (lanes as f32) * LANE_WIDTH + 10.0;
    let (response, painter) = ui.allocate_painter(
        egui::vec2(total_width, ROW_HEIGHT),
        egui::Sense::hover(),
    );

    let rect = response.rect;
    let top_y = rect.top();
    let center_y = rect.center().y;
    let bottom_y = rect.bottom();

    let lane_x = |lane: usize| -> f32 {
        rect.left() + 5.0 + (lane as f32) * LANE_WIDTH + LANE_WIDTH * 0.5
    };

    let node_pos = egui::pos2(lane_x(node.lane), center_y);

    // 1. Pass-through lanes (continuous vertical lines)
    for pass in &node.passing {
        let x = lane_x(pass.lane);
        let color = lane_color(pass.color_index);
        painter.line_segment(
            [egui::pos2(x, top_y), egui::pos2(x, bottom_y)],
            egui::Stroke::new(2.0, color),
        );
    }

    // 2. Incoming lines from top of row to node center
    for inc in &node.incoming {
        let from = egui::pos2(lane_x(inc.lane), top_y);
        let color = lane_color(inc.color_index);
        paint_smooth_curve(&painter, from, node_pos, egui::Stroke::new(2.0, color));
    }

    // 3. Outgoing edges from node center to bottom of row
    for edge in &node.edges {
        let to = egui::pos2(lane_x(edge.parent_lane), bottom_y);
        let color = lane_color(edge.color_index);
        let stroke = if edge.is_merge_edge {
            egui::Stroke::new(1.75, color.gamma_multiply(0.85))
        } else {
            egui::Stroke::new(2.0, color)
        };
        paint_smooth_curve(&painter, node_pos, to, stroke);
    }

    // 4. Commit node (HEAD halo, merge ring, or normal dot)
    let color = lane_color(node.color_index);
    let bg_cutout = if is_selected {
        egui::Color32::from_rgb(38, 56, 86)
    } else {
        ui.visuals().extreme_bg_color
    };

    if is_head {
        painter.circle_filled(node_pos, DOT_RADIUS + 3.0, bg_cutout);
        painter.circle_stroke(
            node_pos,
            DOT_RADIUS + 2.5,
            egui::Stroke::new(1.75, egui::Color32::from_rgb(240, 200, 90)),
        );
    }

    if node.is_merge {
        painter.circle_filled(node_pos, DOT_RADIUS + 1.0, bg_cutout);
        painter.circle_stroke(node_pos, DOT_RADIUS + 0.5, egui::Stroke::new(2.0, color));
        painter.circle_filled(node_pos, 1.8, color);
    } else {
        painter.circle_filled(node_pos, DOT_RADIUS, color);
        painter.circle_stroke(node_pos, DOT_RADIUS, egui::Stroke::new(1.0, bg_cutout));
    }

    let short = node.commit_id.to_string();
    response.on_hover_text(format!("Commit {}", &short[..7.min(short.len())]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::revwalk::RevWalk;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "bm_git_graph_test_{}_{}",
                std::process::id(),
                n
            ));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn commit_graph_maintains_continuous_lanes_across_branches_and_merges() {
        let dir = TempDir::new();
        let repo = git2::Repository::init(&dir.0).unwrap();
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Graph Tester").unwrap();
        cfg.set_str("user.email", "graph@example.com").unwrap();
        let sig = repo.signature().unwrap();

        let make_commit = |file: &str, body: &str, msg: &str, parents: &[&git2::Commit]| -> Oid {
            std::fs::write(dir.0.join(file), body).unwrap();
            let mut idx = repo.index().unwrap();
            idx.add_path(std::path::Path::new(file)).unwrap();
            idx.write().unwrap();
            let tree = repo.find_tree(idx.write_tree().unwrap()).unwrap();
            repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, parents).unwrap()
        };

        let c0 = make_commit("f.txt", "0\n", "root", &[]);
        let c0_obj = repo.find_commit(c0).unwrap();
        let c1 = make_commit("f.txt", "1\n", "main1", &[&c0_obj]);
        let c1_obj = repo.find_commit(c1).unwrap();

        // Create feature branch off c0
        repo.branch("feat", &c0_obj, false).unwrap();
        repo.set_head("refs/heads/feat").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
        let f1 = make_commit("feat.txt", "f1\n", "feat1", &[&c0_obj]);
        let f1_obj = repo.find_commit(f1).unwrap();

        // Back to initial branch and merge feat
        let main_ref = repo
            .branches(Some(git2::BranchType::Local))
            .unwrap()
            .filter_map(|b| b.ok())
            .find_map(|(b, _)| b.name().ok().filter(|n| *n != "feat").map(|s| s.to_string()))
            .unwrap();
        repo.set_head(&format!("refs/heads/{}", main_ref)).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force())).unwrap();
        let _merge = make_commit("merged.txt", "m\n", "merge feat", &[&c1_obj, &f1_obj]);

        let commits = RevWalk::all(&repo).unwrap();
        let graph = CommitGraph::build(&commits);
        assert_eq!(graph.nodes.len(), 4);
        assert!(graph.max_lanes >= 2);
        assert!(graph.nodes[0].is_merge);
        assert_eq!(graph.nodes[0].edges.len(), 2);

        // Continuity invariant: every active lane exiting row `i` enters row `i + 1`
        for i in 0..graph.nodes.len() - 1 {
            let mut exiting: HashSet<usize> = graph.nodes[i].passing.iter().map(|l| l.lane).collect();
            for e in &graph.nodes[i].edges {
                exiting.insert(e.parent_lane);
            }
            let mut entering: HashSet<usize> = graph.nodes[i + 1].passing.iter().map(|l| l.lane).collect();
            for inc in &graph.nodes[i + 1].incoming {
                entering.insert(inc.lane);
            }
            assert_eq!(exiting, entering, "lane mismatch between row {} and {}", i, i + 1);
        }
    }
}
