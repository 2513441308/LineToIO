use super::brush_controls;
use crate::ui_style::{self, BrushPopup};
use egui::{CursorIcon, Pos2, Rect, Vec2, pos2, vec2};
use lineto_io::settings::BrushPanelPosition::{self, Bottom, Left, Right};
use lineto_theme::Theme;

const SLIM_WIDTH: f32 = 144.0;
const WIDE_WIDTH: f32 = 248.0;
const ERASER_WIDTH: f32 = 166.0;
const COMPACT_BOTTOM_WIDTH: f32 = 320.0;
const MODE_BUTTON_WIDTH: f32 = 48.0;
const GRIP: f32 = 10.0;
const SNAP_ENTER: f32 = 48.0;
const SNAP_EXIT: f32 = 64.0;
const SNAP_CARD_REACH: f32 = 48.0;
const SNAP_MOVEMENT: f32 = 8.0;
const WEBPAGE_DOCK_STRIP: f32 = 24.0;
const CONTENT_GAP: f32 = 4.0;

#[derive(Default)]
pub(super) struct PropertyPanel {
    side_compact: Option<bool>,
    bottom_compact: bool,
    widths: [Option<f32>; 4],
    heights: [Option<f32>; 4],
    measured_heights: [Option<f32>; 4],
    resize: Option<PanelResize>,
    preference: BrushPanelPosition,
    dock_centered: bool,
    dock: BrushPanelPosition,
    dock_anchor: Option<Pos2>,
    floating: Option<Pos2>,
    drag: Option<PanelDrag>,
    layout_revision: u64,
}

#[derive(Clone, Copy)]
pub(super) enum PanelKind {
    Brush,
    Eraser,
    Webpage,
    Standard { side_width: f32, bottom_width: f32 },
}

impl PanelKind {
    fn id(self) -> egui::Id {
        egui::Id::new(match self {
            Self::Brush => "brush_properties",
            Self::Eraser => "eraser_properties",
            Self::Webpage => "webpage_properties",
            Self::Standard { .. } => "object_properties",
        })
    }

    fn default_width(self, dock: BrushPanelPosition, compact: bool) -> f32 {
        match (dock, self, compact) {
            (Bottom, Self::Eraser, true) => 212.0,
            (Bottom, _, true) => COMPACT_BOTTOM_WIDTH,
            (Bottom, Self::Eraser, false) => brush_controls::BOTTOM_ERASER_WIDTH,
            (Bottom, Self::Brush, false) => brush_controls::BOTTOM_PEN_WIDTH,
            (Bottom, Self::Webpage, false) => WIDE_WIDTH,
            (Bottom, Self::Standard { bottom_width, .. }, false) => bottom_width,
            (_, _, true) => SLIM_WIDTH,
            (_, Self::Eraser, false) => ERASER_WIDTH,
            (_, Self::Brush, false) => WIDE_WIDTH,
            (_, Self::Webpage, false) => WIDE_WIDTH,
            (_, Self::Standard { side_width, .. }, false) => side_width,
        }
    }
}

struct PanelResize {
    press: Pos2,
    start: Vec2,
    axes: Vec2,
    requested: Vec2,
}

struct PanelDrag {
    offset: Vec2,
    start: Pos2,
    origin: Pos2,
    snap: Option<BrushPanelPosition>,
    preview: Option<Rect>,
    measured_destination: Option<(Vec2, f32)>,
}

impl PropertyPanel {
    pub(super) fn docked_position(&self) -> Option<BrushPanelPosition> {
        (self.floating.is_none() && self.drag.is_none()).then_some(self.dock)
    }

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
            self.dock_anchor = None;
            self.floating = None;
            self.cancel_drag();
            self.change_layout(ctx);
        }

        let id = kind.id();
        let webpage = matches!(kind, PanelKind::Webpage);
        let size = self.display_size(self.dock, available.size(), kind);
        let (pointer, press, down, released) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.press_origin(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        let grip_position = if self.floating.is_some() {
            Left
        } else {
            self.dock
        };
        if down && let Some(press) = press {
            let started = ctx.drag_started_id();
            if let Some(grip) = ResizeGrip::ALL
                .into_iter()
                .find(|grip| Some(grip.id(id)) == started)
            {
                self.resize = Some(PanelResize {
                    press,
                    start: size,
                    axes: grip.axes(grip_position),
                    requested: size,
                });
                super::close_property_popups(ctx);
            }
        }
        let resize_captured = self.resize.is_some();
        if let Some(mut resize) = self.resize.take() {
            if let Some(pointer) = pointer {
                resize.requested = resize.start + (pointer - resize.press) * resize.axes;
            }
            if down {
                self.resize = Some(resize);
            } else if released {
                self.finish_resize(resize, available.size(), kind);
            }
        }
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
                preview: None,
                measured_destination: None,
            });
            super::close_property_popups(ctx);
        }

        let drag_captured = self.drag.is_some();
        let preview = self.track_drag(ctx, available, kind, size, &mut content);

        let bottom = self.dock == Bottom;
        let slot = self.slot(self.dock, kind);
        let compact = self.compact(self.dock, kind);
        let limit = self.size_limit(self.dock, available.size(), kind);
        let size = self.display_size(self.dock, available.size(), kind);
        let padding = panel_padding(bottom);
        let margin = outer_margin(bottom);
        let mut inner = limit - Vec2::splat(margin);
        if inner.x < 96.0 || inner.y < 64.0 {
            self.cancel_drag();
            super::close_property_popups(ctx);
            return (None, drag_captured || resize_captured);
        }

        let free = self.drag.is_some() || self.floating.is_some();
        let bounds = self.drag.as_ref().map_or_else(
            || self.resting_bounds(available, size, kind),
            |drag| moving_bounds(drag, screen, available, size, kind, margin / 2.0),
        );
        if self.drag.is_none() || webpage {
            inner.y = (size.y - margin).max(0.0);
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
        let mut grip_captured = false;
        let mut height = 0.0;
        let card = egui::Area::new(id)
            .order(egui::Order::Middle)
            .fixed_pos(bounds.min)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                if !webpage && let Some(target) = preview {
                    paint_snap_preview(ui, available, target);
                }
                if self.drag.is_some() {
                    ui.set_clip_rect(ui.clip_rect().intersect(available));
                }
                let card = ui_style::Card::new()
                    .padding(padding)
                    .width(inner.x)
                    .max_height(inner.y);
                let geometry = card.geometry(ui);
                let card = card.show(ui, |ui| {
                    // 先按同一个高度定位和绘制，避免重排时一帧内越过底栏。
                    ui.set_min_height((size.y - margin).max(0.0));
                    ui.spacing_mut().item_spacing = vec2(6.0, CONTENT_GAP);
                    let theme = Theme::light();
                    let title_width = inner.x - MODE_BUTTON_WIDTH - ui.spacing().item_spacing.x;
                    let title_height = ui_style::CONTROL_HEIGHT;
                    let interact_height = ui.spacing().interact_size.y;
                    ui.spacing_mut().interact_size.y = title_height;
                    let header = ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(
                            vec2(title_width, title_height),
                            egui::Sense::hover(),
                        );
                        let galley = ui.painter().layout(
                            title.to_owned(),
                            ui_style::font(ctx, theme.typography.ui_large),
                            ui_style::color(theme.palette.on_surface),
                            f32::INFINITY,
                        );
                        let show_handle = rect.width() >= galley.size().x + 24.0;
                        let title_clipped = rect.width() < galley.size().x;
                        let title_rect = if show_handle {
                            rect.with_max_x(rect.right() - 24.0)
                        } else {
                            rect
                        };
                        ui.painter().with_clip_rect(title_rect).galley(
                            title_rect.left_center() - vec2(0.0, galley.size().y / 2.0),
                            galley,
                            ui_style::color(theme.palette.on_surface),
                        );
                        if show_handle {
                            let handle = rect.right_center() - vec2(8.0, 0.0);
                            for y in [-2.0, 2.0] {
                                ui.painter().hline(
                                    handle.x - 5.0..=handle.x + 5.0,
                                    handle.y + y,
                                    egui::Stroke::new(
                                        1.0,
                                        ui_style::color(theme.palette.text_muted),
                                    ),
                                );
                            }
                        }
                        let mut response = ui.interact(rect, id.with("move"), egui::Sense::drag());
                        if title_clipped {
                            response = response.on_hover_text(title);
                        }
                        let cursor = if response.dragged() {
                            CursorIcon::Grabbing
                        } else {
                            CursorIcon::Grab
                        };
                        header_drag = Some(response.on_hover_and_drag_cursor(cursor));
                        toggle = ui_style::button(
                            ui,
                            if compact { "宽版" } else { "细长" },
                            false,
                            vec2(MODE_BUTTON_WIDTH, title_height),
                        )
                        .clicked();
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
                grip_captured = resize_grips(ui, id, rect, if free { Left } else { self.dock });
                if webpage && let Some(target) = preview {
                    paint_webpage_snap_preview(ui, available, target, geometry.content);
                }
                rect
            });

        if self.measured_heights[slot].is_none_or(|old| (old - height).abs() > 0.5) {
            self.measured_heights[slot] = Some(height);
            ctx.request_repaint();
        }
        let captured = drag_captured
            || resize_captured
            || grip_captured
            || header_drag
                .is_some_and(|header| header.is_pointer_button_down_on() || header.drag_stopped());
        if !captured && toggle {
            self.set_compact(!compact);
            self.change_layout(ctx);
        }
        let visible = if self.drag.is_some() {
            card.inner.intersect(available)
        } else {
            card.inner
        };
        (visible.is_positive().then_some(visible), captured)
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.resize = None;
    }

    fn track_drag(
        &mut self,
        ctx: &egui::Context,
        available: Rect,
        kind: PanelKind,
        size: Vec2,
        content: impl FnOnce(&mut egui::Ui, bool, BrushPopup),
    ) -> Option<Rect> {
        let mut drag = self.drag.take()?;
        let (pointer, hover, down, released) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.hover_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        let screen = ctx.content_rect();
        let webpage = matches!(kind, PanelKind::Webpage);
        if let Some(pointer) = pointer {
            drag.origin = pointer - drag.offset;
            if !webpage {
                let moving = Rect::from_min_size(drag.origin, size);
                drag.snap = snap_edge(screen, available, pointer, moving, &drag);
            }
        }
        if webpage {
            let hit =
                hover.and_then(|pointer| webpage_snap_edge(screen, available, pointer, drag.snap));
            if released && !down {
                // 松手使用上一帧显示的落点，前提是指针还在同一贴边区。
                if let (Some(dock), Some(target)) = (hit, drag.preview)
                    && hit == drag.snap
                {
                    self.finish_dock(ctx, dock, Some(target.min));
                    return None;
                }
                drag.snap = None;
            } else {
                drag.snap = hit;
            }
        }

        let mut preview = None;
        if (down || released)
            && let Some(dock) = drag.snap
        {
            let size = self.snap_size(ctx, available, dock, kind, &mut drag, content);
            let target = dock_bounds(available, dock, size, webpage.then_some(drag.origin));
            if down {
                preview = Some(target);
            } else {
                self.finish_dock(ctx, dock, webpage.then_some(target.min));
            }
        } else if released {
            self.dock_anchor = None;
            self.floating = Some(free_bounds(available, drag.origin, size).min);
        }
        if down {
            drag.preview = preview;
            self.drag = Some(drag);
        }
        preview
    }

    fn finish_dock(&mut self, ctx: &egui::Context, dock: BrushPanelPosition, anchor: Option<Pos2>) {
        if (dock == Bottom) != (self.dock == Bottom) {
            self.change_layout(ctx);
        }
        self.dock = dock;
        self.dock_centered = true;
        self.dock_anchor = anchor;
        self.floating = None;
    }

    fn snap_size(
        &mut self,
        ctx: &egui::Context,
        available: Rect,
        dock: BrushPanelPosition,
        kind: PanelKind,
        drag: &mut PanelDrag,
        content: impl FnOnce(&mut egui::Ui, bool, BrushPopup),
    ) -> Vec2 {
        let mut size = self.display_size(dock, available.size(), kind);
        if (dock == Bottom) != (self.dock == Bottom) {
            let limit = self.size_limit(dock, available.size(), kind);
            let height = match drag.measured_destination {
                Some((key, height)) if key == limit => height,
                _ => measure_destination(ctx, kind.id(), available, dock, limit, content),
            };
            drag.measured_destination = Some((limit, height));
            self.measured_heights[self.slot(dock, kind)] = Some(height);
            size.y = height.min(limit.y);
        }
        size
    }

    fn resting_bounds(&self, available: Rect, size: Vec2, kind: PanelKind) -> Rect {
        if let Some(origin) = self.floating {
            return free_bounds(available, origin, size);
        }
        let bounds = dock_bounds(available, self.dock, size, self.dock_anchor);
        if self.dock_centered || !matches!(kind, PanelKind::Webpage | PanelKind::Standard { .. }) {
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

    fn compact(&self, dock: BrushPanelPosition, kind: PanelKind) -> bool {
        if dock == Bottom {
            self.bottom_compact
        } else {
            self.side_compact
                .unwrap_or(matches!(kind, PanelKind::Brush))
        }
    }

    fn set_compact(&mut self, compact: bool) {
        if self.dock == Bottom {
            self.bottom_compact = compact;
        } else {
            self.side_compact = Some(compact);
        }
    }

    fn slot(&self, dock: BrushPanelPosition, kind: PanelKind) -> usize {
        usize::from(dock == Bottom) * 2 + usize::from(self.compact(dock, kind))
    }

    fn finish_resize(&mut self, resize: PanelResize, available: Vec2, kind: PanelKind) {
        let slot = self.slot(self.dock, kind);
        let size = self.clamp_size(self.dock, resize.requested, available, kind);
        let limit = self.size_limit(self.dock, available, kind);
        if resize.axes.x != 0.0 && (size.x - resize.start.x).abs() > 0.5 {
            let narrow = kind.default_width(self.dock, true);
            let wide = kind.default_width(self.dock, false);
            self.set_compact(size.x <= (narrow + wide) / 2.0);
            let dest = self.slot(self.dock, kind);
            self.widths[dest] = Some(size.x);
            if dest != slot {
                self.heights[dest] = self.heights[slot];
                self.measured_heights[dest] = self.measured_heights[slot];
            }
        }
        if resize.axes.y != 0.0 && (resize.requested.y - resize.start.y).abs() > 0.5 {
            let natural = self.measured_heights[slot]
                .unwrap_or(limit.y)
                .min(available.y);
            let dest = self.slot(self.dock, kind);
            self.heights[dest] = (resize.requested.y < natural - 0.5).then_some(size.y);
        }
    }

    fn size_limit(&self, dock: BrushPanelPosition, available: Vec2, kind: PanelKind) -> Vec2 {
        let slot = self.slot(dock, kind);
        let compact = self.compact(dock, kind);
        let mut requested = vec2(
            self.widths[slot].unwrap_or_else(|| kind.default_width(dock, compact)),
            self.heights[slot].unwrap_or(available.y),
        );
        if dock == self.dock
            && let Some(resize) = &self.resize
        {
            if resize.axes.x != 0.0 {
                requested.x = resize.requested.x;
            }
            if resize.axes.y != 0.0 {
                requested.y = resize.requested.y;
            }
        }
        self.clamp_size(dock, requested, available, kind)
    }

    fn display_size(&self, dock: BrushPanelPosition, available: Vec2, kind: PanelKind) -> Vec2 {
        let mut size = self.size_limit(dock, available, kind);
        let natural_height =
            self.measured_heights[self.slot(dock, kind)].unwrap_or(match (dock, kind) {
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
            (_, PanelKind::Eraser) => (SLIM_WIDTH, 184.0, 128.0),
            (_, PanelKind::Standard { .. }) => (SLIM_WIDTH, 408.0, 128.0),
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
        panel: dock_bounds(available, dock, limit, None),
        above: None,
    };
    show_content(&mut ui, width, bottom, |ui| content(ui, bottom, placement));
    ui_style::CONTROL_HEIGHT + CONTENT_GAP + ui.min_size().y + margin
}

fn dock_bounds(
    available: Rect,
    dock: BrushPanelPosition,
    size: Vec2,
    anchor: Option<Pos2>,
) -> Rect {
    let anchor = anchor.unwrap_or_else(|| available.center() - size / 2.0);
    let origin = match dock {
        Left => pos2(available.left(), anchor.y),
        Right => pos2(available.right() - size.x, anchor.y),
        Bottom => pos2(anchor.x, available.bottom() - size.y),
    };
    free_bounds(available, origin, size)
}

fn free_bounds(available: Rect, origin: Pos2, size: Vec2) -> Rect {
    Rect::from_min_size(origin.max(available.min).min(available.max - size), size)
}

fn moving_bounds(
    drag: &PanelDrag,
    screen: Rect,
    available: Rect,
    size: Vec2,
    kind: PanelKind,
    inset: f32,
) -> Rect {
    if matches!(kind, PanelKind::Webpage) {
        return free_bounds(available, drag.origin, size);
    }
    // 只限制绘制位置，停靠仍由 track_drag 按实际指针和原始位置判断。
    let mut origin = drag
        .origin
        .max(screen.min - drag.offset)
        .min(screen.max - drag.offset);
    let lowest_header = available.bottom() - inset - ui_style::CONTROL_HEIGHT;
    origin.y = origin.y.min(lowest_header).max(available.top());
    origin.x = origin.x.clamp(available.left(), available.right() - size.x);
    Rect::from_min_size(origin, size)
}

fn webpage_snap_edge(
    screen: Rect,
    available: Rect,
    pointer: Pos2,
    previous: Option<BrushPanelPosition>,
) -> Option<BrushPanelPosition> {
    if !screen.contains(pointer) || pointer.y < available.top() {
        return None;
    }
    [
        (Left, pointer.x - screen.left()),
        (Right, screen.right() - pointer.x),
        (Bottom, screen.bottom() - pointer.y),
    ]
    .into_iter()
    .filter(|(_, distance)| *distance <= WEBPAGE_DOCK_STRIP)
    .min_by(|(a, a_distance), (b, b_distance)| {
        (Some(*b) == previous)
            .cmp(&(Some(*a) == previous))
            .then_with(|| a_distance.total_cmp(b_distance))
    })
    .map(|(dock, _)| dock)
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
    // 落点可能比拖动中的卡片更宽，使用整个工作区作为绘制范围。
    egui::Painter::new(ui.ctx().clone(), ui.layer_id(), available).rect(
        target,
        ui_style::frame().corner_radius,
        brand.gamma_multiply(0.09),
        egui::Stroke::new(1.0, brand.gamma_multiply(0.35)),
        egui::StrokeKind::Inside,
    );

    record_snap_target(ui.ctx(), target);
}

fn paint_webpage_snap_preview(ui: &egui::Ui, available: Rect, target: Rect, content: Rect) {
    if !ui.is_visible() {
        return;
    }
    let brand = ui_style::color(Theme::light().palette.brand);
    let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), available);
    // 只在控件区域之外画轮廓。横竖布局交叠时，输入和按钮仍保持原样。
    let content = content.expand(2.0).intersect(available);
    let middle = available
        .with_min_y(content.top())
        .with_max_y(content.bottom());
    for clip in [
        available.with_max_y(content.top()),
        available.with_min_y(content.bottom()),
        middle.with_max_x(content.left()),
        middle.with_min_x(content.right()),
    ] {
        if clip.intersect(target).is_positive() {
            painter.with_clip_rect(clip).rect_stroke(
                target,
                ui_style::frame().corner_radius,
                egui::Stroke::new(2.0, brand),
                egui::StrokeKind::Inside,
            );
        }
    }
    record_snap_target(ui.ctx(), target);
}

fn record_snap_target(ctx: &egui::Context, target: Rect) {
    use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
    record(
        ctx,
        LayoutNode::new("tool_panel_snap_target", NodeKind::LayoutControl, target),
    );
}

#[derive(Clone, Copy, Debug, Hash)]
enum ResizeGrip {
    Width,
    Height,
    Corner,
}

impl ResizeGrip {
    const ALL: [Self; 3] = [Self::Width, Self::Height, Self::Corner];

    fn id(self, panel: egui::Id) -> egui::Id {
        panel.with(("resize", self))
    }

    fn axes(self, position: BrushPanelPosition) -> Vec2 {
        let (x, y) = match position {
            Left => (1.0, 1.0),
            Right => (-1.0, 1.0),
            Bottom => (2.0, -1.0),
        };
        match self {
            Self::Width => vec2(x, 0.0),
            Self::Height => vec2(0.0, y),
            Self::Corner => vec2(x, y),
        }
    }
}

fn resize_grips(
    ui: &mut egui::Ui,
    panel: egui::Id,
    rect: Rect,
    position: BrushPanelPosition,
) -> bool {
    use BrushPanelPosition::{Bottom, Left, Right};
    let (x, y) = match position {
        Left => (rect.right(), rect.bottom()),
        Right => (rect.left(), rect.bottom()),
        Bottom => (rect.right(), rect.top()),
    };
    let axes = ResizeGrip::Corner.axes(position);
    let (x_direction, y_direction) = (axes.x.signum(), axes.y.signum());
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
    let mut captured = false;
    for (grip, hit, cursor) in [
        (ResizeGrip::Width, vertical, CursorIcon::ResizeHorizontal),
        (ResizeGrip::Height, horizontal, CursorIcon::ResizeVertical),
        (ResizeGrip::Corner, corner, diagonal),
    ] {
        let response = ui
            .interact(hit, grip.id(panel), egui::Sense::drag())
            .on_hover_and_drag_cursor(cursor);
        let color = ui_style::color(if response.hovered() || response.dragged() {
            theme.palette.brand
        } else {
            theme.palette.border
        });
        let stroke = egui::Stroke::new(2.0, color);
        let center = hit.center();
        match grip {
            ResizeGrip::Width => {
                ui.painter()
                    .vline(center.x, center.y - 10.0..=center.y + 10.0, stroke)
            }
            ResizeGrip::Height => {
                ui.painter()
                    .hline(center.x - 10.0..=center.x + 10.0, center.y, stroke)
            }
            ResizeGrip::Corner => ui.painter().line_segment(
                [
                    pos2(x - 9.0 * x_direction, y - 3.0 * y_direction),
                    pos2(x - 3.0 * x_direction, y - 9.0 * y_direction),
                ],
                stroke,
            ),
        };
        captured |=
            response.is_pointer_button_down_on() || response.dragged() || response.drag_stopped();
    }
    captured
}
