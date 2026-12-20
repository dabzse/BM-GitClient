// BM::GitClient — Reusable hierarchical file tree builder and renderer
//
// Powers tree vs flat views across Working Tree sidebars and Changed Files panels.
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::conf::settings::FileViewMode;
use std::hash::Hash;

/// A node in a repository relative-path tree.
#[derive(Debug, Clone)]
pub struct FileTreeNode<T> {
    /// Segment label shown at this tree level (compacted dirs join with `/`).
    pub name: String,
    /// Full relative path from repository root (`a/b` for dirs, `a/b/c.rs` for files).
    pub full_path: String,
    /// Sorted child nodes (directories first, then files).
    pub children: Vec<FileTreeNode<T>>,
    /// Attached payload when this node represents a file entry.
    pub item: Option<T>,
}

impl<T> FileTreeNode<T> {
    /// Returns `true` when this node acts as a folder (no file payload or has children).
    pub fn is_dir(&self) -> bool {
        self.item.is_none() || !self.children.is_empty()
    }

    /// Count all file items contained in this subtree.
    pub fn leaf_count(&self) -> usize {
        usize::from(self.item.is_some())
            + self.children.iter().map(Self::leaf_count).sum::<usize>()
    }

    /// Collect relative paths of all file payloads within this subtree.
    pub fn collect_leaf_paths(&self, out: &mut Vec<String>) {
        if self.item.is_some() {
            out.push(self.full_path.clone());
        }
        for child in &self.children {
            child.collect_leaf_paths(out);
        }
    }
}

/// Build a sorted, folder-compacted tree from `(relative_path, item)` entries.
pub fn build_file_tree<'a, T>(
    entries: impl IntoIterator<Item = (&'a str, T)>,
) -> Vec<FileTreeNode<T>> {
    let mut roots: Vec<FileTreeNode<T>> = Vec::new();

    for (raw_path, payload) in entries {
        let normalized = raw_path.replace('\\', "/");
        let segments: Vec<&str> = normalized
            .split('/')
            .filter(|s| !s.is_empty() && *s != ".")
            .collect();

        if segments.is_empty() {
            roots.push(FileTreeNode {
                name: raw_path.to_string(),
                full_path: raw_path.to_string(),
                children: Vec::new(),
                item: Some(payload),
            });
            continue;
        }

        insert_segments(&mut roots, &segments, 0, &normalized, payload);
    }

    compact_and_sort(&mut roots);
    roots
}

fn insert_segments<T>(
    nodes: &mut Vec<FileTreeNode<T>>,
    segments: &[&str],
    depth: usize,
    leaf_full_path: &str,
    payload: T,
) {
    let seg = segments[depth];
    let is_last = depth + 1 == segments.len();

    if let Some(pos) = nodes.iter().position(|n| n.name == seg) {
        if is_last {
            nodes[pos].full_path = leaf_full_path.to_string();
            nodes[pos].item = Some(payload);
        } else {
            insert_segments(
                &mut nodes[pos].children,
                segments,
                depth + 1,
                leaf_full_path,
                payload,
            );
        }
        return;
    }

    if is_last {
        nodes.push(FileTreeNode {
            name: seg.to_string(),
            full_path: leaf_full_path.to_string(),
            children: Vec::new(),
            item: Some(payload),
        });
    } else {
        let dir_path = segments[..=depth].join("/");
        let mut dir_node = FileTreeNode {
            name: seg.to_string(),
            full_path: dir_path,
            children: Vec::new(),
            item: None,
        };
        insert_segments(
            &mut dir_node.children,
            segments,
            depth + 1,
            leaf_full_path,
            payload,
        );
        nodes.push(dir_node);
    }
}

fn compact_and_sort<T>(nodes: &mut Vec<FileTreeNode<T>>) {
    for node in nodes.iter_mut() {
        compact_and_sort(&mut node.children);
        while node.item.is_none()
            && node.children.len() == 1
            && node.children[0].item.is_none()
        {
            let child = node.children.remove(0);
            node.name = format!("{}/{}", node.name, child.name);
            node.full_path = child.full_path;
            node.children = child.children;
        }
    }

    nodes.sort_by(|a, b| {
        b.is_dir()
            .cmp(&a.is_dir())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Compact `[List | Tree]` switcher with an optional one-click `"★ Default"` button
/// when the active tab view differs from [`default_mode`].
pub fn render_view_mode_toggle(
    ui: &mut egui::Ui,
    mode: &mut FileViewMode,
    default_mode: FileViewMode,
) -> Option<FileViewMode> {
    let mut make_default: Option<FileViewMode> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if ui
            .selectable_label(*mode == FileViewMode::Flat, "List")
            .on_hover_text("Flat file paths")
            .clicked()
        {
            *mode = FileViewMode::Flat;
        }
        if ui
            .selectable_label(*mode == FileViewMode::Tree, "Tree")
            .on_hover_text("Hierarchical folder tree")
            .clicked()
        {
            *mode = FileViewMode::Tree;
        }
        if *mode != default_mode {
            if ui
                .small_button("★")
                .on_hover_text("Make this the default file view across repositories")
                .clicked()
            {
                make_default = Some(*mode);
            }
        }
    });

    make_default
}

/// Render a [`FileTreeNode`] forest recursively using collapsing folder headers.
pub fn render_tree<T, ID, A, FLeaf, FDirTrailing, FDirMenu>(
    ui: &mut egui::Ui,
    id_scope: ID,
    nodes: &[FileTreeNode<T>],
    state: &mut A,
    render_leaf: &mut FLeaf,
    render_dir_trailing: &mut FDirTrailing,
    render_dir_menu: &mut FDirMenu,
) where
    ID: Hash + Copy + std::fmt::Debug,
    FLeaf: FnMut(&mut egui::Ui, &str, &T, &mut A),
    FDirTrailing: FnMut(&mut egui::Ui, &FileTreeNode<T>, &mut A),
    FDirMenu: FnMut(&mut egui::Ui, &FileTreeNode<T>, &mut A),
{
    ui.scope(|ui| {
        // Keep tree indentation compact and truncate nested labels so the
        // enclosing panel can resize narrower without content pushing it open.
        ui.spacing_mut().indent = ui.spacing().indent.min(12.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        render_tree_inner(
            ui,
            id_scope,
            nodes,
            state,
            render_leaf,
            render_dir_trailing,
            render_dir_menu,
        );
    });
}

fn render_tree_inner<T, ID, A, FLeaf, FDirTrailing, FDirMenu>(
    ui: &mut egui::Ui,
    id_scope: ID,
    nodes: &[FileTreeNode<T>],
    state: &mut A,
    render_leaf: &mut FLeaf,
    render_dir_trailing: &mut FDirTrailing,
    render_dir_menu: &mut FDirMenu,
) where
    ID: Hash + Copy + std::fmt::Debug,
    FLeaf: FnMut(&mut egui::Ui, &str, &T, &mut A),
    FDirTrailing: FnMut(&mut egui::Ui, &FileTreeNode<T>, &mut A),
    FDirMenu: FnMut(&mut egui::Ui, &FileTreeNode<T>, &mut A),
{
    for node in nodes {
        if node.is_dir() && !node.children.is_empty() {
            let count = node.leaf_count();
            let dir_color = ui.visuals().text_color();
            let header = egui::RichText::new(format!("{}/ ({})", node.name, count))
                .size(11.0)
                .color(dir_color.gamma_multiply(0.85));

            let state_id = ui.make_persistent_id((id_scope, &node.full_path));
            let mut cs = egui::collapsing_header::CollapsingState::load_with_default_open(
                ui.ctx(),
                state_id,
                true,
            );
            let mut label_clicked = false;
            let header_res = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                cs.show_toggle_button(ui, egui::collapsing_header::paint_default_icon);
                crate::ui::right_left_row(
                    ui,
                    0.0,
                    |ui| {
                        render_dir_trailing(ui, node, state);
                    },
                    |ui| {
                        let lbl_resp = ui
                            .add(
                                egui::Label::new(header)
                                    .selectable(false)
                                    .truncate()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_text(&node.full_path);
                        if lbl_resp.clicked() {
                            label_clicked = true;
                        }
                        lbl_resp
                    },
                )
            });
            if label_clicked {
                cs.toggle(ui);
            }
            header_res
                .inner
                .context_menu(|ui| render_dir_menu(ui, node, state));

            cs.show_body_indented(&header_res.response, ui, |ui| {
                if let Some(ref item) = node.item {
                    render_leaf(ui, &node.name, item, state);
                }
                render_tree_inner(
                    ui,
                    id_scope,
                    &node.children,
                    state,
                    render_leaf,
                    render_dir_trailing,
                    render_dir_menu,
                );
            });
        } else if let Some(ref item) = node.item {
            render_leaf(ui, &node.name, item, state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_compacts_single_child_folders_and_sorts_dirs_first() {
        let items = vec![
            ("src/ui/dialogs/settings.rs", 1usize),
            ("Cargo.toml", 2),
            ("src/ui/dialogs/workspace.rs", 3),
            ("src/app.rs", 4),
            ("README.md", 5),
        ];

        let tree = build_file_tree(items);
        // Root has directory "src" first, then files "Cargo.toml", "README.md".
        assert_eq!(tree.len(), 3);
        assert_eq!(tree[0].name, "src");
        assert!(tree[0].is_dir());
        assert_eq!(tree[0].leaf_count(), 3);

        assert_eq!(tree[1].name, "Cargo.toml");
        assert_eq!(tree[1].item, Some(2));
        assert_eq!(tree[2].name, "README.md");
        assert_eq!(tree[2].item, Some(5));

        // Inside "src": compacted folder "ui/dialogs" comes before "app.rs".
        let src_children = &tree[0].children;
        assert_eq!(src_children.len(), 2);
        assert_eq!(src_children[0].name, "ui/dialogs");
        assert_eq!(src_children[0].full_path, "src/ui/dialogs");
        assert_eq!(src_children[0].children.len(), 2);
        assert_eq!(src_children[0].children[0].name, "settings.rs");
        assert_eq!(src_children[0].children[1].name, "workspace.rs");
        assert_eq!(src_children[1].name, "app.rs");

        let mut folder_paths = Vec::new();
        src_children[0].collect_leaf_paths(&mut folder_paths);
        assert_eq!(
            folder_paths,
            vec![
                "src/ui/dialogs/settings.rs",
                "src/ui/dialogs/workspace.rs"
            ]
        );
    }
}
