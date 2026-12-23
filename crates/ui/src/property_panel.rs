use super::brush_controls;
use crate::ui_style::{self, BrushPopup};
use egui::{CursorIcon, Pos2, Rect, Vec2, pos2, vec2};
use lineto_io::settings::BrushPanelPosition::{self, Bottom, Left, Right};
use lineto_theme::Theme;

const SLIM_WIDTH: f32 = 144.0;
const WIDE_WIDTH: f32 = 248.0;
const ERASER_WIDTH: f32 = 166.0;
const GRIP: f32 = 10.0;
const SNAP_ENTER: f32 = 48.0;
const SNAP_EXIT: f32 = 64.0;
const SNAP_CARD_REACH: f32 = 48.0;
const SNAP_MOVEMENT: f32 = 8.0;
const CONTENT_GAP: f32 = 4.0;

#[derive(Default)]
pub(super) struct PropertyPanel {
    wide: bool,
    widths: [Option<f32>; 3],
    heights: [Option<f32>; 3],
    measured_heights: [Option<f32>; 3],
    resize_start: Vec2,
    preference: BrushPanelPosition,
    dock_centered: bool,
    dock: BrushPanelPosition,
    floating: Option<Pos2>,
    drag: Option<PanelDrag>,
    layout_revision: u64,
}

#[derive(Clone, Copy)]
pub(super) enum PanelKind {
    Brush,
    Eraser,
    Standard { side_width: f32, bottom_width: f32 },
}

impl PanelKind {
    fn id(self) -> egui::Id {
        egui::Id::new(match self {
            Self::Brush => "brush_properties",
            Self::Eraser => "eraser_properties",
            Self::Standard { .. } => "object_properties",
        })
    }

    fn show_toggle(self, bottom: bool) -> bool {
        matches!(self, Self::Brush) && !bottom
    }

    fn header_height(self, bottom: bool) -> f32 {
        if self.show_toggle(bottom) {
            ui_style::CONTROL_HEIGHT
        } else {
            22.0
        }
    }
}

struct PanelDrag {
    offset: Vec2,
    start: Pos2,
    origin: Pos2,
    snap: Option<BrushPanelPosition>,
    measured_destination: Option<(Vec2, f32)>,
}

impl PropertyPanel {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        available: Rect,
        preference: BrushPanelPosition,
        kind: PanelKind,
        title: &str,
        scroll_id: (u64, u64),
        mut content: impl FnMut(&mut egui::Ui, bool, BrushPopup),
    ) -> (Option<Rect>, bool) {
        let screen = ctx.content_rect();
        if self.preference != preference {
            self.preference = preference;
            self.dock = preference;
            self.dock_centered = true;
            self.floating = None;
            self.drag = None;
            self.change_layout(ctx);
        }

        let id = kind.id();
        let size = self.display_size(self.dock, available.size(), kind);
        let (pointer, press, down, released) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        if self.drag.is_none()
            && down
            && ctx.drag_started_id() == Some(id.with("move"))
            && let Some(start) = press
        {
            let origin = self.resting_bounds(available, size, kind).min;
            self.drag = Some(PanelDrag {
                offset: start - origin,
                start,
                origin,
                snap: None,
                measured_destination: None,
            });
            super::close_property_popups(ctx);
        }

        let drag_captured = self.drag.is_some();
        let mut preview = None;
        if let Some(mut drag) = self.drag.take() {
            if let Some(pointer) = pointer {
                drag.origin = pointer - drag.offset;
                let moving = Rect::from_min_size(drag.origin, size);
                drag.snap = snap_edge(screen, available, pointer, moving, &drag);
            }
            if (down || released)
                && let Some(dock) = drag.snap
            {
                let mut target_size = self.display_size(dock, available.size(), kind);
                if (dock == Bottom) != (self.dock == Bottom) {
                    let limit = self.size_limit(dock, available.size(), kind);
                    let height = match drag.measured_destination {
                        Some((key, height)) if key == limit => height,
                        _ => {
                            measure_destination(ctx, id, available, dock, limit, kind, &mut content)
                        }
                    };
                    drag.measured_destination = Some((limit, height));
                    self.measured_heights[self.slot(dock)] = Some(height);
                    target_size.y = height.min(limit.y);
                }
                if down {
                    preview = Some(dock_bounds(available, dock, target_size));
                } else {
                    if (dock == Bottom) != (self.dock == Bottom) {
                        self.change_layout(ctx);
                    }
                    self.dock = dock;
                    self.dock_centered = true;
                    self.floating = None;
                }
            } else if released {
                self.floating = Some(free_bounds(available, drag.origin, size).min);
            }
            if down {
                self.drag = Some(drag);
            }
        }

        let bottom = self.dock == Bottom;
        let slot = self.slot(self.dock);
        let limit = self.size_limit(self.dock, available.size(), kind);
        let size = self.display_size(self.dock, available.size(), kind);
        let padding = panel_padding(bottom);
        let margin = outer_margin(bottom);
        let mut inner = limit - Vec2::splat(margin);
        if inner.x < 96.0 || inner.y < 64.0 {
            self.drag = None;
            super::close_property_popups(ctx);
            return (None, drag_captured);
        }

        let free = self.drag.is_some() || self.floating.is_some();
        let bounds = if let Some(drag) = &self.drag {
            // 保留按下时的抓取位置，避免卡片碰到工作区边缘时先于鼠标停下。
            let origin = drag
                .origin
                .max(screen.min - drag.offset)
                .min(screen.max - drag.offset);
            Rect::from_min_size(origin, size)
        } else {
            self.resting_bounds(available, size, kind)
        };
        if self.drag.is_none() {
            inner.y = inner.y.min(available.bottom() - bounds.top() - margin);
        }
        let position = if free && !bottom {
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
        let card = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(bounds.min)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                if let Some(target) = preview {
                    paint_snap_preview(ui, available, target);
                }
                let card = ui_style::Card::new()
                    .padding(padding)
                    .width(inner.x)
                    .max_height(inner.y);
                let geometry = card.geometry(ui);
                let card = card.show(ui, |ui| {
                    // 滚动条的显隐动画不能改变底部卡片与预览框的对齐。
                    if bottom {
                        ui.set_min_height((size.y - margin).max(0.0));
                    }
                    ui.spacing_mut().item_spacing = vec2(6.0, CONTENT_GAP);
                    let theme = Theme::light();
                    let show_toggle = kind.show_toggle(bottom);
                    let title_width = inner.x - if show_toggle { 54.0 } else { 0.0 };
                    let title_height = kind.header_height(bottom);
                    let interact_height = ui.spacing().interact_size.y;
                    ui.spacing_mut().interact_size.y = title_height;
                    let header = ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(title_width, title_height),
                            egui::Sense::hover(),
                        );
                        let title_rect = rect.with_max_x(rect.right() - 24.0);
                        let title = ui.painter().layout(
                            title.to_owned(),
                            ui_style::font(ctx, theme.typography.ui_large),
                            ui_style::color(theme.palette.on_surface),
                            f32::INFINITY,
                        );
                        ui.painter().with_clip_rect(title_rect).galley(
                            title_rect.left_center() - vec2(0.0, title.size().y / 2.0),
                            title,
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
                    let scroll_bounds = ui.available_rect_before_wrap();
                    let scroll = egui::ScrollArea::vertical()
                        .id_salt(("properties_scroll", &scroll_id, self.layout_revision))
                        .auto_shrink([false, true])
                        .max_width(inner.x)
                        .max_height(ui.available_height().max(0.0))
                        .min_scrolled_width(0.0)
                        .min_scrolled_height(0.0)
                        .animated(false)
                        .show(ui, |ui| {
                            show_content(ui, inner.x, bottom, |ui| content(ui, bottom, placement));
                        });
                    height = header.response.rect.height()
                        + ui.spacing().item_spacing.y
                        + scroll.content_size.y
                        + margin;
                    (
                        header.response.rect,
                        scroll_bounds,
                        scroll.inner_rect,
                        scroll.content_size,
                    )
                });
                let rect = card.response.rect;
                record_card_layout(ctx, geometry, rect, card.inner);
                resize = resize_grips(ui, rect, if free { Left } else { self.dock });
                rect
            });

        if self.measured_heights[slot].is_none_or(|old| (old - height).abs() > 0.5) {
            self.measured_heights[slot] = Some(height);
            ctx.request_repaint();
        }
        let mut captured = drag_captured
            || header_drag
                .is_some_and(|header| header.is_pointer_button_down_on() || header.drag_stopped());
        if !drag_captured && toggle {
            self.wide = !self.wide;
            self.change_layout(ctx);
        } else if !drag_captured && let Some(resize) = resize {
            captured = true;
            if let Some(delta) = resize.delta {
                if resize.started {
                    self.resize_start = card.inner.size();
                    super::close_property_popups(ctx);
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

    fn resting_bounds(&self, available: Rect, size: Vec2, kind: PanelKind) -> Rect {
        if let Some(origin) = self.floating {
            return free_bounds(available, origin, size);
        }
        let bounds = dock_bounds(available, self.dock, size);
        if self.dock_centered || !matches!(kind, PanelKind::Standard { .. }) {
            bounds
        } else {
            bounds.translate(vec2(0.0, available.top() - bounds.top()))
        }
    }

    fn change_layout(&mut self, ctx: &egui::Context) {
        super::close_property_popups(ctx);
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

    fn size_limit(&self, dock: BrushPanelPosition, available: Vec2, kind: PanelKind) -> Vec2 {
        let default_width = match (dock, kind) {
            (Bottom, PanelKind::Eraser) => brush_controls::BOTTOM_ERASER_WIDTH,
            (Bottom, PanelKind::Brush) => brush_controls::BOTTOM_PEN_WIDTH,
            (Bottom, PanelKind::Standard { bottom_width, .. }) => bottom_width,
            (_, PanelKind::Eraser) => ERASER_WIDTH,
            (_, PanelKind::Standard { side_width, .. }) => side_width,
            _ if self.wide => WIDE_WIDTH,
            _ => SLIM_WIDTH,
        };
        let slot = self.slot(dock);
        let requested = vec2(
            self.widths[slot].unwrap_or(default_width),
            self.heights[slot].unwrap_or(available.y),
        );
        self.clamp_size(dock, requested, available, kind)
    }

    fn display_size(&self, dock: BrushPanelPosition, available: Vec2, kind: PanelKind) -> Vec2 {
        let mut size = self.size_limit(dock, available, kind);
        let natural_height = self.measured_heights[self.slot(dock)].unwrap_or(match (dock, kind) {
            (Bottom, PanelKind::Standard { .. }) => 170.0,
            (Bottom, _) => 102.0,
            (_, PanelKind::Eraser) => 172.0,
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
        kind: PanelKind,
    ) -> Vec2 {
        let (min_width, max_width, min_height) = match (dock, kind) {
            (Bottom, PanelKind::Eraser) => (212.0, brush_controls::BOTTOM_ERASER_WIDTH, 94.0),
            (Bottom, PanelKind::Brush) => (256.0, brush_controls::BOTTOM_PEN_WIDTH, 112.0),
            (Bottom, PanelKind::Standard { bottom_width, .. }) => (256.0, bottom_width, 112.0),
            (_, PanelKind::Eraser) => (144.0, 184.0, 128.0),
            (_, PanelKind::Standard { .. }) => (240.0, 408.0, 128.0),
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

fn record_card_layout(
    ctx: &egui::Context,
    geometry: ui_style::CardGeometry,
    panel: Rect,
    (header, scroll, viewport, content_size): (Rect, Rect, Rect, Vec2),
) {
    use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
    let content = panel.intersect(geometry.content);
    let height = viewport.height().min(content_size.y);
    let visible = viewport
        .with_max_y(viewport.top() + height)
        .intersect(content);
    let scrollbar =
        Rect::from_min_max(visible.right_top(), pos2(content.right(), visible.bottom()));
    let occupied = if height + 0.5 < content_size.y {
        scrollbar
    } else {
        scrollbar.with_max_x(scrollbar.left())
    };
    for node in [
        LayoutNode::new("property_panel", NodeKind::LayoutControl, panel)
            .allocated(geometry.outer)
            .content(content)
            .clip(panel),
        LayoutNode::new("property_header", NodeKind::LayoutControl, header)
            .parent("property_panel")
            .allocated(geometry.content.with_max_y(header.bottom()))
            .clip(header.intersect(content)),
        LayoutNode::new("property_scroll", NodeKind::ScrollViewport, visible)
            .parent("property_panel")
            .allocated(scroll)
            .clip(visible),
        LayoutNode::new("property_scrollbar", NodeKind::Scrollbar, occupied)
            .parent("property_panel")
            .allocated(scrollbar),
    ] {
        record(ctx, node);
    }
}

fn panel_padding(bottom: bool) -> i8 {
    if bottom { 10 } else { 12 }
}

fn outer_margin(bottom: bool) -> f32 {
    2.0 * (f32::from(panel_padding(bottom)) + ui_style::frame().stroke.width)
}

fn show_content(ui: &mut egui::Ui, width: f32, bottom: bool, content: impl FnOnce(&mut egui::Ui)) {
    let width = (width - ui_style::scroll_bar_width(ui.ctx()) - 1.0).max(1.0);
    ui.set_width(width);
    if bottom {
        let layout = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
        ui.allocate_ui_with_layout(vec2(width, 0.0), layout, |ui| {
            let spacing = Theme::light().spacing;
            ui.spacing_mut().item_spacing = vec2(spacing.md, spacing.sm);
            content(ui);
        });
    } else {
        content(ui);
    }
}

fn measure_destination(
    ctx: &egui::Context,
    panel_id: egui::Id,
    available: Rect,
    dock: BrushPanelPosition,
    limit: Vec2,
    kind: PanelKind,
    content: impl FnOnce(&mut egui::Ui, bool, BrushPopup),
) -> f32 {
    // 跨越横竖布局时，用目标布局的控件实际尺寸画落点。
    let bottom = dock == Bottom;
    let margin = outer_margin(bottom);
    let width = limit.x - margin;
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
    let placement = BrushPopup {
        position: dock,
        panel: dock_bounds(available, dock, limit),
        above: None,
    };
    show_content(&mut ui, width, bottom, |ui| content(ui, bottom, placement));
    kind.header_height(bottom) + CONTENT_GAP + ui.min_size().y + margin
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
    available: Rect,
    pointer: Pos2,
    moving: Rect,
    drag: &PanelDrag,
) -> Option<BrushPanelPosition> {
    if !screen.expand(SNAP_EXIT).contains(pointer) || pointer.y < screen.top() {
        return None;
    }
    let motion = pointer - drag.start;
    if drag.snap.is_none() && motion.length_sq() < SNAP_MOVEMENT * SNAP_MOVEMENT {
        return None;
    }
    let edges = [
        (
            Left,
            pointer.x - screen.left(),
            moving.left() - available.left(),
            -motion.x,
        ),
        (
            Right,
            screen.right() - pointer.x,
            available.right() - moving.right(),
            motion.x,
        ),
        (
            Bottom,
            available.bottom() - pointer.y,
            available.bottom() - moving.bottom(),
            motion.y,
        ),
    ];
    let candidates = edges
        .into_iter()
        .filter_map(|(dock, pointer, edge, motion)| {
            let active = drag.snap == Some(dock);
            let threshold = if active { SNAP_EXIT } else { SNAP_ENTER };
            // 卡片碰边也能触发，但仍要求指针在附近，避免宽卡片横跨窗口时误吸附。
            let approaching = motion > SNAP_MOVEMENT;
            let reachable = pointer <= threshold
                || ((approaching || active)
                    && pointer <= threshold + SNAP_CARD_REACH
                    && edge <= 0.0);
            (reachable && (active || (pointer <= threshold && motion >= 0.0) || approaching))
                .then_some((dock, active, pointer.max(0.0)))
        });
    candidates
        .min_by(|(_, a_active, a_distance), (_, b_active, b_distance)| {
            b_active
                .cmp(a_active)
                .then_with(|| a_distance.total_cmp(b_distance))
        })
        .map(|(dock, _, _)| dock)
}

fn paint_snap_preview(ui: &egui::Ui, available: Rect, target: Rect) {
    if !ui.is_visible() {
        return;
    }
    let brand = ui_style::color(Theme::light().palette.brand);
    // 与卡片在同一层，先画落点，移动中的卡片自然盖在落点上。
    egui::Painter::new(ui.ctx().clone(), ui.layer_id(), available).rect(
        target,
        ui_style::frame().corner_radius,
        brand.gamma_multiply(0.09),
        egui::Stroke::new(1.0, brand.gamma_multiply(0.35)),
        egui::StrokeKind::Inside,
    );

    use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
    record(
        ui.ctx(),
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
