// BM::GitClient — Integrated window chrome (left/right window controls, drag & edge resize)
// SPDX-License-Identifier: AGPL-3.0-or-later

use crate::conf::settings::WindowButtonPosition;
use egui::viewport::ResizeDirection;

#[derive(Clone, Copy)]
enum WinBtn {
    Close,
    Minimize,
    Maximize,
}

/// Render Close / Minimize / Maximize buttons in standard Left or Right layout.
pub fn render_window_controls(ui: &mut egui::Ui, pos: WindowButtonPosition) {
    if pos == WindowButtonPosition::System {
        return;
    }

    let is_maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let is_focused = ui.ctx().input(|i| i.focused);

    let order = match pos {
        WindowButtonPosition::Left => [WinBtn::Close, WinBtn::Minimize, WinBtn::Maximize],
        WindowButtonPosition::Right => [WinBtn::Minimize, WinBtn::Maximize, WinBtn::Close],
        WindowButtonPosition::System => return,
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let btn_size = egui::vec2(14.0, 14.0);

        for kind in order {
            let (rect, resp) = ui.allocate_exact_size(btn_size, egui::Sense::click());
            let hovered = resp.hovered();
            let base_color = match kind {
                WinBtn::Close => egui::Color32::from_rgb(232, 92, 84),
                WinBtn::Minimize => egui::Color32::from_rgb(235, 182, 68),
                WinBtn::Maximize => egui::Color32::from_rgb(74, 194, 102),
            };
            let fill = if hovered {
                base_color
            } else if is_focused {
                base_color.gamma_multiply(0.88)
            } else if ui.visuals().dark_mode {
                egui::Color32::from_rgb(72, 76, 88)
            } else {
                egui::Color32::from_rgb(190, 195, 205)
            };

            let painter = ui.painter();
            let center = rect.center();
            painter.circle_filled(center, 6.0, fill);

            if hovered {
                let icon_stroke = egui::Stroke::new(1.3, egui::Color32::from_rgb(24, 24, 28));
                match kind {
                    WinBtn::Close => {
                        let d = 2.6;
                        painter.line_segment(
                            [center - egui::vec2(d, d), center + egui::vec2(d, d)],
                            icon_stroke,
                        );
                        painter.line_segment(
                            [center + egui::vec2(-d, d), center + egui::vec2(d, -d)],
                            icon_stroke,
                        );
                    }
                    WinBtn::Minimize => {
                        let d = 3.2;
                        painter.line_segment(
                            [center - egui::vec2(d, 0.0), center + egui::vec2(d, 0.0)],
                            icon_stroke,
                        );
                    }
                    WinBtn::Maximize => {
                        if is_maximized {
                            let r = egui::Rect::from_center_size(center, egui::vec2(5.2, 5.2));
                            painter.rect_stroke(r, 0.5, icon_stroke, egui::StrokeKind::Middle);
                        } else {
                            let d = 3.0;
                            painter.line_segment(
                                [center - egui::vec2(d, 0.0), center + egui::vec2(d, 0.0)],
                                icon_stroke,
                            );
                            painter.line_segment(
                                [center - egui::vec2(0.0, d), center + egui::vec2(0.0, d)],
                                icon_stroke,
                            );
                        }
                    }
                }
            }

            let tip = match kind {
                WinBtn::Close => "Close window",
                WinBtn::Minimize => "Minimize",
                WinBtn::Maximize => {
                    if is_maximized {
                        "Restore window"
                    } else {
                        "Maximize window"
                    }
                }
            };
            let clicked = resp.on_hover_text(tip).clicked();

            if clicked {
                match kind {
                    WinBtn::Close => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                    WinBtn::Minimize => {
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    }
                    WinBtn::Maximize => {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                    }
                }
            }
        }
    });
}

/// Handle StartDrag and double-click Maximize on a titlebar response.
pub fn handle_titlebar_drag(ui: &egui::Ui, response: &egui::Response) {
    if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        let is_maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
    }
}

/// Enable outer edge/corner resizing when native window decorations are disabled.
pub fn handle_edge_resize(ctx: &egui::Context, custom_chrome: bool) {
    if !custom_chrome {
        return;
    }
    let (maximized, fullscreen, pos, primary_pressed) = ctx.input(|i| {
        (
            i.viewport().maximized.unwrap_or(false),
            i.viewport().fullscreen.unwrap_or(false),
            i.pointer.hover_pos(),
            i.pointer.primary_pressed(),
        )
    });
    if maximized || fullscreen || ctx.dragged_id().is_some() {
        return;
    }
    let Some(pos) = pos else {
        return;
    };

    const EDGE: f32 = 4.0;
    let rect = ctx.content_rect();
    let left = pos.x <= rect.min.x + EDGE;
    let right = pos.x >= rect.max.x - EDGE;
    let top = pos.y <= rect.min.y + EDGE;
    let bottom = pos.y >= rect.max.y - EDGE;

    let dir_and_cursor = match (left, right, top, bottom) {
        (true, false, true, false) => Some((ResizeDirection::NorthWest, egui::CursorIcon::ResizeNorthWest)),
        (false, true, true, false) => Some((ResizeDirection::NorthEast, egui::CursorIcon::ResizeNorthEast)),
        (true, false, false, true) => Some((ResizeDirection::SouthWest, egui::CursorIcon::ResizeSouthWest)),
        (false, true, false, true) => Some((ResizeDirection::SouthEast, egui::CursorIcon::ResizeSouthEast)),
        (true, false, false, false) => Some((ResizeDirection::West, egui::CursorIcon::ResizeWest)),
        (false, true, false, false) => Some((ResizeDirection::East, egui::CursorIcon::ResizeEast)),
        (false, false, true, false) => Some((ResizeDirection::North, egui::CursorIcon::ResizeNorth)),
        (false, false, false, true) => Some((ResizeDirection::South, egui::CursorIcon::ResizeSouth)),
        _ => None,
    };

    if let Some((dir, cursor)) = dir_and_cursor {
        ctx.set_cursor_icon(cursor);
        if primary_pressed {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }
}
