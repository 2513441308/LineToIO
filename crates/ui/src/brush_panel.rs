use super::brush_controls;
use crate::ui_style::{self, BrushPopup};
use egui::{CursorIcon, Rect, Vec2, pos2, vec2};
use lineto_doc::Style;
use lineto_io::settings::{BrushPanelPosition, ShortcutPresets};
use lineto_theme::Theme;

const SLIM_WIDTH: f32 = 144.0;
const WIDE_WIDTH: f32 = 248.0;
const BOTTOM_SIZE: Vec2 = vec2(800.0, 158.0);
const GRIP: f32 = 10.0;

#[derive(Default)]
pub(super) struct BrushPanel {
    wide: bool,
    side_sizes: [Option<Vec2>; 2],
    bottom_size: Option<Vec2>,
    resize_start: Vec2,
    position: BrushPanelPosition,
    // 位置或布局改变时重置滚动视口，不丢掉两种模式的手动尺寸。
    layout_revision: u64,
}

impl BrushPanel {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        available: Rect,
        position: BrushPanelPosition,
        style: &mut Style,
        shortcuts: &ShortcutPresets,
    ) -> Option<Rect> {
        if self.position != position {
            self.position = position;
            self.change_layout(ctx);
        }
        let bounds = self.bounds(available);
        let size = bounds.size() - ui_style::frame().total_margin().sum();
        if size.x < 96.0 || size.y < ui_style::CONTROL_HEIGHT + 12.0 {
            brush_controls::close_popups(ctx);
            return None;
        }
        let bottom = position == BrushPanelPosition::Bottom;
        let placement = BrushPopup {
            position,
            panel: bounds,
        };
        let mut toggle = false;
        let mut resize = None;
        let card = egui::Area::new(egui::Id::new("brush_properties"))
            .order(egui::Order::Middle)
            .fixed_pos(bounds.min)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                let card = ui_style::Card::new().width(size.x).max_height(size.y);
                let geometry = card.geometry(ui);
                let card = card.show(ui, |ui| {
                    ui.set_min_height(size.y);
                    ui.horizontal(|ui| {
                        let theme = Theme::light();
                        ui.label(
                            egui::RichText::new("画笔")
                                .size(theme.typography.ui_large)
                                .strong(),
                        );
                        if !bottom {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let label = if self.wide { "细长" } else { "宽版" };
                                    toggle = ui_style::button(
                                        ui,
                                        label,
                                        false,
                                        vec2(48.0, ui_style::CONTROL_HEIGHT),
                                    )
                                    .clicked();
                                },
                            );
                        }
                    });
                    let height = ui.available_height().max(0.0);
                    let content_width = (size.x - ui_style::scroll_bar_width(ctx)).max(1.0);
                    let scroll = if bottom {
                        egui::ScrollArea::both()
                    } else {
                        egui::ScrollArea::vertical()
                    };
                    scroll
                        .id_salt(("brush_properties_scroll", self.layout_revision))
                        .auto_shrink([false, false])
                        .max_width(size.x)
                        .max_height(height)
                        .min_scrolled_width(0.0)
                        .min_scrolled_height(0.0)
                        .animated(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            if bottom {
                                brush_controls::bottom_pen(ui, style, shortcuts, placement);
                            } else {
                                ui.set_width(content_width);
                                brush_controls::pen(ui, style, shortcuts, true, Some(placement));
                            }
                        });
                });
                let rect = card.response.rect;
                resize = resize_grips(ui, rect, position);
                use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
                record(
                    ctx,
                    LayoutNode::new("property_panel", NodeKind::LayoutControl, rect)
                        .allocated(geometry.outer)
                        .content(rect.intersect(geometry.content))
                        .clip(rect),
                );
                rect
            });
        if toggle {
            self.wide = !self.wide;
            self.change_layout(ctx);
        } else if let Some((started, delta)) = resize {
            if started {
                self.resize_start = bounds.size();
            }
            let size = self.clamp_size(self.resize_start + delta, available.size());
            if size == bounds.size() {
                return Some(card.inner);
            }
            if bottom {
                self.bottom_size = Some(size);
            } else {
                self.side_sizes[usize::from(self.wide)] = Some(size);
            }
            ctx.request_repaint();
        }
        Some(card.inner)
    }

    fn change_layout(&mut self, ctx: &egui::Context) {
        brush_controls::close_popups(ctx);
        self.layout_revision = self.layout_revision.wrapping_add(1);
        ctx.request_repaint();
    }

    fn bounds(&self, available: Rect) -> Rect {
        let desired = match self.position {
            BrushPanelPosition::Bottom => self.bottom_size.unwrap_or(BOTTOM_SIZE),
            _ => self.side_sizes[usize::from(self.wide)].unwrap_or(if self.wide {
                vec2(WIDE_WIDTH, 326.0)
            } else {
                vec2(SLIM_WIDTH, 392.0)
            }),
        };
        let size = self.clamp_size(desired, available.size());
        let origin = match self.position {
            BrushPanelPosition::Left => available.left_top(),
            BrushPanelPosition::Right => pos2(available.right() - size.x, available.top()),
            BrushPanelPosition::Bottom => pos2(
                available.center().x - size.x / 2.0,
                available.bottom() - size.y,
            ),
        };
        Rect::from_min_size(origin, size)
    }

    fn clamp_size(&self, size: Vec2, available: Vec2) -> Vec2 {
        let (min, max) = if self.position == BrushPanelPosition::Bottom {
            (vec2(240.0, 126.0), vec2(available.x, available.y * 0.56))
        } else {
            (
                vec2(SLIM_WIDTH, 152.0),
                vec2((available.x - 188.0).min(448.0), available.y),
            )
        };
        let max = max.min(available).max(Vec2::ZERO);
        size.max(min.min(max)).min(max)
    }
}

fn resize_grips(
    ui: &mut egui::Ui,
    rect: Rect,
    position: BrushPanelPosition,
) -> Option<(bool, Vec2)> {
    use BrushPanelPosition::{Bottom, Left, Right};
    let (x, y, x_direction, y_direction, horizontal_scale) = match position {
        Left => (rect.right(), rect.bottom(), 1.0, 1.0, 1.0),
        Right => (rect.left(), rect.bottom(), -1.0, 1.0, 1.0),
        Bottom => (rect.right(), rect.top(), 1.0, -1.0, 2.0),
    };
    let corner = Rect::from_two_pos(
        pos2(x, y),
        pos2(x - GRIP * x_direction, y - GRIP * y_direction),
    );
    let vertical = Rect::from_min_max(
        pos2(corner.left(), rect.top() + GRIP),
        pos2(corner.right(), rect.bottom() - GRIP),
    );
    let horizontal = Rect::from_min_max(
        pos2(rect.left() + GRIP, corner.top()),
        pos2(rect.right() - GRIP, corner.bottom()),
    );
    let diagonal = if position == Left {
        CursorIcon::ResizeNwSe
    } else {
        CursorIcon::ResizeNeSw
    };
    let theme = Theme::light();
    let mut drag = None;
    for (id, hit, cursor, axes) in [
        (
            "width",
            vertical,
            CursorIcon::ResizeHorizontal,
            vec2(x_direction * horizontal_scale, 0.0),
        ),
        (
            "height",
            horizontal,
            CursorIcon::ResizeVertical,
            vec2(0.0, y_direction),
        ),
        (
            "corner",
            corner,
            diagonal,
            vec2(x_direction * horizontal_scale, y_direction),
        ),
    ] {
        let response = ui
            .interact(hit, ui.id().with(("brush_resize", id)), egui::Sense::drag())
            .on_hover_and_drag_cursor(cursor);
        let color = ui_style::color(if response.hovered() || response.dragged() {
            theme.palette.brand
        } else {
            theme.palette.border
        });
        let stroke = egui::Stroke::new(2.0, color);
        let center = hit.center();
        match id {
            "width" => ui
                .painter()
                .vline(center.x, center.y - 10.0..=center.y + 10.0, stroke),
            "height" => ui
                .painter()
                .hline(center.x - 10.0..=center.x + 10.0, center.y, stroke),
            _ => ui.painter().line_segment(
                [
                    pos2(x - 9.0 * x_direction, y - 3.0 * y_direction),
                    pos2(x - 3.0 * x_direction, y - 9.0 * y_direction),
                ],
                stroke,
            ),
        };
        if let Some(delta) = response.total_drag_delta() {
            drag = Some((response.drag_started(), delta * axes));
        }
    }
    drag
}
