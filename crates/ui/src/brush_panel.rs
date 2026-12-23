use super::brush_controls;
use crate::ui_style::{self, BrushPopup};
use egui::{CursorIcon, Pos2, Rect, Vec2, pos2, vec2};
use lineto_io::settings::BrushPanelPosition::{self, Bottom, Left, Right};
use lineto_theme::Theme;

const SLIM_WIDTH: f32 = 144.0;
const WIDE_WIDTH: f32 = 248.0;
const ERASER_WIDTH: f32 = 166.0;
const GRIP: f32 = 10.0;
const SNAP_ENTER: f32 = 26.0;
const SNAP_EXIT: f32 = 42.0;
const CONTENT_GAP: f32 = 4.0;

#[derive(Default)]
pub(super) struct BrushPanel {
    wide: bool,
    widths: [Option<f32>; 3],
    heights: [Option<f32>; 3],
    measured_heights: [Option<f32>; 3],
    resize_start: Vec2,
    preference: BrushPanelPosition,
    dock: BrushPanelPosition,
    floating: Option<Pos2>,
    drag: Option<PanelDrag>,
    layout_revision: u64,
}

struct PanelDrag {
    offset: Vec2,
    origin: Pos2,
    snap: Option<BrushPanelPosition>,
}

impl BrushPanel {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        available: Rect,
        preference: BrushPanelPosition,
        eraser: bool,
        mut content: impl FnMut(&mut egui::Ui, bool, BrushPopup),
    ) -> (Option<Rect>, bool) {
        let screen = ctx.content_rect();
        if self.preference != preference {
            self.preference = preference;
            self.dock = preference;
            self.floating = None;
            self.drag = None;
            self.change_layout(ctx);
        }

        let bottom = self.dock == Bottom;
        let slot = self.slot(self.dock);
        let limit = self.size_limit(self.dock, available.size(), eraser);
        let size = self.display_size(self.dock, available.size(), eraser);
        let padding = panel_padding(bottom);
        let margin = outer_margin(bottom);
        let mut inner = limit - Vec2::splat(margin);
        if inner.x < 96.0 || inner.y < 64.0 {
            self.drag = None;
            brush_controls::close_popups(ctx);
            return (None, false);
        }

        let pointer = ctx.input(|i| i.pointer.interact_pos());
        if let (Some(drag), Some(pointer)) = (&mut self.drag, pointer) {
            drag.origin = pointer - drag.offset;
            drag.snap = snap_edge(screen, pointer, drag.snap);
        }
        let free_origin = self.drag.as_ref().map(|drag| drag.origin).or(self.floating);
        let bounds = free_origin.map_or_else(
            || dock_bounds(available, self.dock, size),
            |pos| free_bounds(available, pos, size),
        );
        inner.y = inner.y.min(available.bottom() - bounds.top() - margin);
        let position = if free_origin.is_some() && !bottom {
            if screen.right() - bounds.right() >= bounds.left() - screen.left() {
                Left
            } else {
                Right
            }
        } else {
            self.dock
        };
        let placement = BrushPopup {
            position,
            panel: bounds,
            above: None,
        };
        let mut toggle = false;
        let mut header_drag = None;
        let mut resize = None;
        let mut height = 0.0;
        let id = egui::Id::new(if eraser {
            "eraser_properties"
        } else {
            "brush_properties"
        });
        let card = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(bounds.min)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                let card = ui_style::Card::new()
                    .padding(padding)
                    .width(inner.x)
                    .max_height(inner.y);
                let geometry = card.geometry(ui);
                let card = card.show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, CONTENT_GAP);
                    let title = if eraser { "橡皮擦" } else { "画笔" };
                    let theme = Theme::light();
                    let show_toggle = !bottom && !eraser;
                    let title_width = inner.x - if show_toggle { 54.0 } else { 0.0 };
                    let title_height = header_height(bottom, eraser);
                    let interact_height = ui.spacing().interact_size.y;
                    ui.spacing_mut().interact_size.y = title_height;
                    let header = ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(title_width, title_height),
                            egui::Sense::hover(),
                        );
                        ui.painter().text(
                            rect.left_center(),
                            egui::Align2::LEFT_CENTER,
                            title,
                            ui_style::font(ctx, theme.typography.ui_large),
                            ui_style::color(theme.palette.on_surface),
                        );
                        let handle = rect.right_center() - vec2(8.0, 0.0);
                        for y in [-2.0, 2.0] {
                            ui.painter().hline(
                                handle.x - 5.0..=handle.x + 5.0,
                                handle.y + y,
                                egui::Stroke::new(1.0, ui_style::color(theme.palette.text_muted)),
                            );
                        }
                        let response = ui.interact(rect, id.with("move"), egui::Sense::drag());
                        let cursor = if response.dragged() {
                            CursorIcon::Grabbing
                        } else {
                            CursorIcon::Grab
                        };
                        header_drag = Some(response.on_hover_and_drag_cursor(cursor));
                        if show_toggle {
                            toggle = ui_style::button(
                                ui,
                                if self.wide { "细长" } else { "宽版" },
                                false,
                                vec2(48.0, ui_style::CONTROL_HEIGHT),
                            )
                            .clicked();
                        }
                    });
                    ui.spacing_mut().interact_size.y = interact_height;
                    let scroll = if bottom {
                        egui::ScrollArea::both()
                    } else {
                        egui::ScrollArea::vertical()
                    };
                    let scroll = scroll
                        .id_salt(("properties_scroll", self.layout_revision))
                        .auto_shrink([false, true])
                        .max_width(inner.x)
                        .max_height(ui.available_height().max(0.0))
                        .min_scrolled_width(0.0)
                        .min_scrolled_height(0.0)
                        .animated(false)
                        .show(ui, |ui| {
                            if !bottom {
                                ui.set_width(
                                    (inner.x - ui_style::scroll_bar_width(ctx) - 1.0).max(1.0),
                                );
                            }
                            content(ui, bottom, placement);
                        });
                    let horizontal_bar = if bottom && scroll.content_size.x > inner.x + 0.5 {
                        ui_style::scroll_bar_width(ctx)
                    } else {
                        0.0
                    };
                    height = header.response.rect.height()
                        + ui.spacing().item_spacing.y
                        + scroll.content_size.y
                        + horizontal_bar
                        + margin;
                });
                let rect = card.response.rect;
                resize = resize_grips(
                    ui,
                    rect,
                    if free_origin.is_some() {
                        Left
                    } else {
                        self.dock
                    },
                );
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

        if self.measured_heights[slot].is_none_or(|old| (old - height).abs() > 0.5) {
            self.measured_heights[slot] = Some(height);
            ctx.request_repaint();
        }
        let mut captured = false;
        if let Some(header) = header_drag {
            captured |= header.is_pointer_button_down_on() || header.drag_stopped();
            if header.drag_started()
                && let Some(pointer) = pointer
            {
                let offset = pointer - header.total_drag_delta().unwrap_or_default() - bounds.min;
                self.drag = Some(PanelDrag {
                    offset,
                    origin: pointer - offset,
                    snap: snap_edge(screen, pointer, None),
                });
                brush_controls::close_popups(ctx);
            }
        }
        if let Some(drag) = &self.drag {
            captured = true;
            if !ctx.input(|i| i.pointer.primary_down()) {
                let drag = self.drag.take();
                if let Some(drag) = drag
                    && ctx.input(|i| i.pointer.primary_released())
                {
                    if let Some(dock) = drag.snap {
                        if (dock == Bottom) != bottom {
                            self.change_layout(ctx);
                        }
                        self.dock = dock;
                        self.floating = None;
                    } else {
                        self.floating = Some(free_bounds(available, drag.origin, size).min);
                    }
                }
            } else if let Some(dock) = drag.snap {
                let mut target_size = self.display_size(dock, available.size(), eraser);
                if (dock == Bottom) != bottom {
                    let limit = self.size_limit(dock, available.size(), eraser);
                    let height =
                        measure_destination(ctx, id, available, dock, limit, eraser, &mut content);
                    self.measured_heights[self.slot(dock)] = Some(height);
                    target_size.y = height.min(limit.y);
                }
                let target = dock_bounds(available, dock, target_size);
                paint_snap_preview(ctx, available, dock, target);
            }
            ctx.request_repaint();
        } else if toggle {
            self.wide = !self.wide;
            self.change_layout(ctx);
        } else if let Some(resize) = resize {
            captured = true;
            if let Some(delta) = resize.delta {
                if resize.started {
                    self.resize_start = card.inner.size();
                    brush_controls::close_popups(ctx);
                }
                let requested = self.resize_start + delta;
                if resize.axes.x != 0.0 {
                    self.widths[slot] = Some(requested.x);
                }
                if resize.axes.y != 0.0 {
                    let natural = self.measured_heights[slot]
                        .unwrap_or(limit.y)
                        .min(available.height());
                    self.heights[slot] = (requested.y < natural - 0.5).then_some(requested.y);
                }
                ctx.request_repaint();
            }
        }
        (Some(card.inner), captured)
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
    }

    fn change_layout(&mut self, ctx: &egui::Context) {
        brush_controls::close_popups(ctx);
        self.layout_revision = self.layout_revision.wrapping_add(1);
        ctx.request_repaint();
    }

    fn slot(&self, dock: BrushPanelPosition) -> usize {
        if dock == Bottom {
            2
        } else {
            usize::from(self.wide)
        }
    }

    fn size_limit(&self, dock: BrushPanelPosition, available: Vec2, eraser: bool) -> Vec2 {
        let default_width = match (dock, eraser, self.wide) {
            (Bottom, true, _) => brush_controls::BOTTOM_ERASER_WIDTH,
            (Bottom, false, _) => brush_controls::BOTTOM_PEN_WIDTH,
            (_, true, _) => ERASER_WIDTH,
            (_, false, true) => WIDE_WIDTH,
            _ => SLIM_WIDTH,
        };
        let slot = self.slot(dock);
        let requested = vec2(
            self.widths[slot].unwrap_or(default_width),
            self.heights[slot].unwrap_or(available.y),
        );
        self.clamp_size(dock, requested, available, eraser)
    }

    fn display_size(&self, dock: BrushPanelPosition, available: Vec2, eraser: bool) -> Vec2 {
        let mut size = self.size_limit(dock, available, eraser);
        let natural_height =
            self.measured_heights[self.slot(dock)].unwrap_or(match (dock, eraser) {
                (Bottom, _) => 102.0,
                (_, true) => 172.0,
                _ => 278.0,
            });
        size.y = size.y.min(natural_height);
        size
    }

    fn clamp_size(
        &self,
        dock: BrushPanelPosition,
        size: Vec2,
        available: Vec2,
        eraser: bool,
    ) -> Vec2 {
        let (min_width, max_width, min_height) = match (dock, eraser) {
            (Bottom, true) => (192.0, brush_controls::BOTTOM_ERASER_WIDTH, 94.0),
            (Bottom, false) => (240.0, brush_controls::BOTTOM_PEN_WIDTH, 112.0),
            (_, true) => (144.0, 184.0, 128.0),
            _ => (SLIM_WIDTH, 292.0, 144.0),
        };
        let width = if dock == Bottom {
            available.x
        } else {
            (available.x - 188.0).max(min_width)
        };
        let max = vec2(width.min(max_width), available.y)
            .min(available)
            .max(Vec2::ZERO);
        size.max(vec2(min_width, min_height).min(max)).min(max)
    }
}

fn panel_padding(bottom: bool) -> i8 {
    if bottom { 10 } else { 12 }
}

fn outer_margin(bottom: bool) -> f32 {
    2.0 * (f32::from(panel_padding(bottom)) + ui_style::frame().stroke.width)
}

fn header_height(bottom: bool, eraser: bool) -> f32 {
    if bottom || eraser {
        22.0
    } else {
        ui_style::CONTROL_HEIGHT
    }
}

fn measure_destination(
    ctx: &egui::Context,
    panel_id: egui::Id,
    available: Rect,
    dock: BrushPanelPosition,
    limit: Vec2,
    eraser: bool,
    content: impl FnOnce(&mut egui::Ui, bool, BrushPopup),
) -> f32 {
    // 跨越横竖布局时，用目标布局的控件实际尺寸画落点。
    let bottom = dock == Bottom;
    let margin = outer_margin(bottom);
    let width = limit.x - margin;
    let scrollbar = ui_style::scroll_bar_width(ctx);
    let mut ui = egui::Ui::new(
        ctx.clone(),
        panel_id.with("measure_destination"),
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                available.min,
                vec2(width, available.height()),
            ))
            .invisible(),
    );
    ui.spacing_mut().item_spacing = vec2(6.0, CONTENT_GAP);
    if !bottom {
        ui.set_width((width - scrollbar - 1.0).max(1.0));
    }
    let placement = BrushPopup {
        position: dock,
        panel: dock_bounds(available, dock, limit),
        above: None,
    };
    content(&mut ui, bottom, placement);
    let horizontal_bar = if bottom && ui.min_size().x > width + 0.5 {
        scrollbar
    } else {
        0.0
    };
    header_height(bottom, eraser) + CONTENT_GAP + ui.min_size().y + margin + horizontal_bar
}

fn dock_bounds(available: Rect, dock: BrushPanelPosition, size: Vec2) -> Rect {
    let center = available.center();
    let origin = match dock {
        Left => pos2(available.left(), center.y - size.y / 2.0),
        Right => pos2(available.right() - size.x, center.y - size.y / 2.0),
        Bottom => pos2(center.x - size.x / 2.0, available.bottom() - size.y),
    };
    Rect::from_min_size(origin, size)
}

fn free_bounds(available: Rect, origin: Pos2, size: Vec2) -> Rect {
    Rect::from_min_size(origin.max(available.min).min(available.max - size), size)
}

fn snap_edge(
    screen: Rect,
    pointer: Pos2,
    previous: Option<BrushPanelPosition>,
) -> Option<BrushPanelPosition> {
    if !screen.expand(SNAP_EXIT).contains(pointer) || pointer.y < screen.top() {
        return None;
    }
    let edges = [
        (Left, (pointer.x - screen.left()).abs()),
        (Right, (screen.right() - pointer.x).abs()),
        (Bottom, (screen.bottom() - pointer.y).abs()),
    ];
    if let Some((dock, _)) = edges
        .iter()
        .find(|(dock, distance)| Some(*dock) == previous && *distance <= SNAP_EXIT)
    {
        return Some(*dock);
    }
    edges
        .into_iter()
        .filter(|(_, distance)| *distance <= SNAP_ENTER)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(edge, _)| edge)
}

fn paint_snap_preview(
    ctx: &egui::Context,
    available: Rect,
    dock: BrushPanelPosition,
    target: Rect,
) {
    let zone = match dock {
        Left => available.with_max_x(target.right() + GRIP),
        Right => available.with_min_x(target.left() - GRIP),
        Bottom => available.with_min_y(target.top() - GRIP),
    }
    .intersect(available);
    let theme = Theme::light();
    let brand = ui_style::color(theme.palette.brand);
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("tool_panel_snap"),
    ));
    painter.rect(
        zone,
        12.0,
        brand.gamma_multiply(0.07),
        egui::Stroke::new(1.0, brand.gamma_multiply(0.28)),
        egui::StrokeKind::Inside,
    );
    painter.rect(
        target,
        12.0,
        brand.gamma_multiply(0.12),
        egui::Stroke::new(1.5, brand.gamma_multiply(0.72)),
        egui::StrokeKind::Inside,
    );

    use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
    record(
        ctx,
        LayoutNode::new("tool_panel_snap_target", NodeKind::LayoutControl, target),
    );
}

struct ResizeGesture {
    started: bool,
    axes: Vec2,
    delta: Option<Vec2>,
}

fn resize_grips(
    ui: &mut egui::Ui,
    rect: Rect,
    position: BrushPanelPosition,
) -> Option<ResizeGesture> {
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
        if response.is_pointer_button_down_on() || response.dragged() || response.drag_stopped() {
            drag = Some(ResizeGesture {
                started: response.drag_started(),
                axes,
                delta: response.total_drag_delta().map(|delta| delta * axes),
            });
        }
    }
    drag
}
