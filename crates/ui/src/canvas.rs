//! 画布视图：视口变换、缩放平移、输入到命令的翻译、绘制。

use egui::{Color32, Pos2, Rect as ERect, Sense, Stroke, StrokeKind};

use lineto_doc::{ElementId, ElementKind, ShapeKind, Style};
use lineto_engine::{Command, Session};
use lineto_geom::Rect;
use lineto_render::DisplayItem;
use lineto_theme::Theme;

use crate::toolbar::{Tool, Toolbar};

/// 画布的可视状态与交互入口。
#[derive(Debug)]
pub struct CanvasView {
    /// 视口左上角对应的文档坐标。
    pub offset_x: f64,
    pub offset_y: f64,
    /// 缩放倍数，1.0 为 100%。
    pub zoom: f64,
    /// 当前主题，供网格与状态绘制取色。
    theme: Theme,
    /// 正在拖拽连线的起点形状。
    connecting_from: Option<ElementId>,
    /// 正在拖动形状时，鼠标上一帧的文档坐标。
    dragging: Option<(ElementId, f64, f64)>,
}

impl Default for CanvasView {
    fn default() -> Self {
        CanvasView::new()
    }
}

impl CanvasView {
    pub fn new() -> Self {
        CanvasView {
            offset_x: 0.0,
            offset_y: 0.0,
            zoom: 1.0,
            theme: Theme::light(),
            connecting_from: None,
            dragging: None,
        }
    }

    /// 切换主题。
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// 文档坐标 → 屏幕坐标（相对画布原点）。
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.offset_x) * self.zoom,
            (y - self.offset_y) * self.zoom,
        )
    }

    /// 屏幕坐标 → 文档坐标。
    pub fn to_doc(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.zoom + self.offset_x, y / self.zoom + self.offset_y)
    }

    /// 以光标为中心缩放，避免内容在缩放时漂移。
    pub fn zoom_at(&mut self, screen_x: f64, screen_y: f64, factor: f64) {
        let (doc_x, doc_y) = self.to_doc(screen_x, screen_y);
        self.zoom = (self.zoom * factor).clamp(0.1, 10.0);
        self.offset_x = doc_x - screen_x / self.zoom;
        self.offset_y = doc_y - screen_y / self.zoom;
    }

    /// 把文档坐标的矩形换算成屏幕坐标的 egui 矩形。
    fn screen_rect(&self, origin: Pos2, bounds: Rect) -> ERect {
        let (x0, y0) = self.to_screen(bounds.min_x, bounds.min_y);
        let (x1, y1) = self.to_screen(bounds.max_x, bounds.max_y);
        ERect::from_min_max(
            origin + egui::vec2(x0 as f32, y0 as f32),
            origin + egui::vec2(x1 as f32, y1 as f32),
        )
    }

    /// 绘制一帧并处理输入。
    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, toolbar: &Toolbar) {
        let viewport = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(viewport, Sense::click_and_drag());
        let origin = viewport.min;

        let input = ui.ctx().input(|i| i.clone());

        // 滚轮缩放：按滚动距离做指数缩放，保证连续且与滚动量成正比。
        // 旧的固定 1.1/0.9 倍率在高精度滚轮下会因事件数多而迅速失控。
        if let Some(hover) = response.hover_pos() {
            let delta = input.smooth_scroll_delta.y;
            if delta.abs() > 0.01 {
                let local = hover - origin;
                // 每 100 像素滚动对应约 12% 缩放，单帧最多 8%，避免快速滚动跳跃。
                let per_pixel = 0.0012_f64;
                let step = (delta as f64 * per_pixel).clamp(-0.08, 0.08);
                let factor = 1.0 + step;
                self.zoom_at(local.x as f64, local.y as f64, factor);
                ui.ctx().request_repaint();
            }
        }

        // 空格 + 拖拽平移。
        if input.key_down(egui::Key::Space) && response.dragged() {
            let delta = response.drag_delta();
            self.offset_x -= (delta.x / self.zoom as f32) as f64;
            self.offset_y -= (delta.y / self.zoom as f32) as f64;
        } else if let Some(pointer) = response.interact_pointer_pos() {
            let local = pointer - origin;
            let (doc_x, doc_y) = self.to_doc(local.x as f64, local.y as f64);

            if response.drag_started() {
                match toolbar.active {
                    Tool::Select => {
                        if let Some(id) = self.hit_test(session, doc_x, doc_y) {
                            self.dragging = Some((id, doc_x, doc_y));
                            session.selection_mut().set(vec![id]);
                        } else {
                            session.selection_mut().clear();
                        }
                    }
                    Tool::Connect => {
                        self.connecting_from = self.hit_test(session, doc_x, doc_y);
                    }
                    Tool::Place(_) => {}
                }
            }

            if response.dragged()
                && matches!(toolbar.active, Tool::Select)
                && let Some((id, last_x, last_y)) = self.dragging
            {
                let dx = doc_x - last_x;
                let dy = doc_y - last_y;
                if dx != 0.0 || dy != 0.0 {
                    session.execute(Command::Translate {
                        ids: vec![id],
                        dx,
                        dy,
                    });
                    self.dragging = Some((id, doc_x, doc_y));
                }
            }

            if response.drag_stopped() {
                if matches!(toolbar.active, Tool::Connect)
                    && let Some(from) = self.connecting_from
                    && let Some(to) = self.hit_test(session, doc_x, doc_y)
                    && from != to
                {
                    session.execute(Command::Connect { from, to });
                }
                self.connecting_from = None;
                self.dragging = None;
            }

            // 放置形状：点击画布生成默认大小的形状。
            if response.clicked()
                && let Tool::Place(kind) = toolbar.active
            {
                let w = 140.0;
                let h = 64.0;
                let bounds = Rect::new(
                    doc_x - w / 2.0,
                    doc_y - h / 2.0,
                    doc_x + w / 2.0,
                    doc_y + h / 2.0,
                );
                session.execute(Command::AddShape {
                    kind,
                    bounds,
                    style: Style::default(),
                });
            }
        } else if response.drag_stopped() {
            self.connecting_from = None;
            self.dragging = None;
        }

        let painter = ui.painter_at(viewport);
        painter.rect_filled(viewport, 0.0, color32(self.theme.palette.background));
        self.draw_grid(&painter, viewport, origin);
        self.draw_elements(&painter, origin, session);
        self.draw_status(&painter, viewport, response.hover_pos());
    }

    /// 返回命中的元素 id：后画的在上层，从后往前找。
    fn hit_test(&self, session: &Session, x: f64, y: f64) -> Option<ElementId> {
        let elements = session.doc().elements();
        for element in elements.iter_rev() {
            match &element.kind {
                ElementKind::Shape { bounds, .. } => {
                    if bounds.contains(lineto_geom::Point::new(x, y)) {
                        return Some(element.id);
                    }
                }
                ElementKind::Arrow {
                    from,
                    to,
                    from_anchor,
                    to_anchor,
                    ..
                } => {
                    let (start, end) = elements.resolve_arrow(*from, *to, *from_anchor, *to_anchor);
                    let segment = lineto_geom::Segment::new(start, end);
                    if segment.distance_to_point(lineto_geom::Point::new(x, y)) < 6.0 {
                        return Some(element.id);
                    }
                }
            }
        }
        None
    }

    /// 网格。参照 Excalidraw 的 `strokeGrid`：
    ///
    /// - 细线用虚线，粗线（每 5 格）用实线，两者颜色不同
    /// - 位置按设备像素对齐，避免线落在像素边界被渲染成两行半透明像素
    /// - 缩放过小时跳过细线，避免糊成一片
    fn draw_grid(&self, painter: &egui::Painter, viewport: ERect, origin: Pos2) {
        const GRID_SIZE: f64 = 20.0;
        const GRID_STEP: i64 = 5;

        let cell = GRID_SIZE * self.zoom;
        let pixels_per_point = painter.ctx().pixels_per_point() as f64;

        let thin_color = color32(self.theme.palette.grid);
        let bold_color = color32(self.theme.palette.grid_bold);
        let thin = Stroke::new(1.0, thin_color);
        let bold = Stroke::new(1.0, bold_color);
        // 虚线长度按屏幕像素给，不随缩放变化，避免缩放时网格"呼吸"。
        let dash = 3.0_f32;
        let gap = 4.0_f32;

        // 文档坐标下的第一条网格线，换算到视口内的像素位置。
        let first_x = (self.offset_x / GRID_SIZE).floor() as i64;
        let first_y = (self.offset_y / GRID_SIZE).floor() as i64;
        let cols = (viewport.width() as f64 / cell).ceil() as i64 + 2;
        let rows = (viewport.height() as f64 / cell).ceil() as i64 + 2;

        for i in 0..cols {
            let index = first_x + i;
            let doc_x = index as f64 * GRID_SIZE;
            let (screen_x, _) = self.to_screen(doc_x, 0.0);
            let x = align_to_pixel(origin.x + screen_x as f32, pixels_per_point);
            let is_bold = index.rem_euclid(GRID_STEP) == 0;
            if !is_bold && cell < 10.0 {
                continue;
            }
            let line = [Pos2::new(x, viewport.min.y), Pos2::new(x, viewport.max.y)];
            if is_bold {
                painter.line_segment(line, bold);
            } else {
                painter.extend(egui::Shape::dashed_line(&line, thin, dash, gap));
            }
        }

        for i in 0..rows {
            let index = first_y + i;
            let doc_y = index as f64 * GRID_SIZE;
            let (_, screen_y) = self.to_screen(0.0, doc_y);
            let y = align_to_pixel(origin.y + screen_y as f32, pixels_per_point);
            let is_bold = index.rem_euclid(GRID_STEP) == 0;
            if !is_bold && cell < 10.0 {
                continue;
            }
            let line = [Pos2::new(viewport.min.x, y), Pos2::new(viewport.max.x, y)];
            if is_bold {
                painter.line_segment(line, bold);
            } else {
                painter.extend(egui::Shape::dashed_line(&line, thin, dash, gap));
            }
        }
    }

    fn draw_elements(&self, painter: &egui::Painter, origin: Pos2, session: &Session) {
        let display = lineto_render::build(session.doc(), session.selection().ids());
        let accent = color32(self.theme.palette.selection);

        for item in &display.items {
            match item {
                DisplayItem::Shape(shape) => {
                    let rect = self.screen_rect(origin, shape.bounds);
                    let fill = color32(shape.style.fill);
                    let stroke_color = if shape.selected {
                        accent
                    } else {
                        color32(shape.style.stroke)
                    };
                    let stroke = Stroke::new(
                        (shape.style.stroke_width * self.zoom as f32).max(1.0),
                        stroke_color,
                    );

                    match shape.kind {
                        ShapeKind::Ellipse => {
                            let radius = rect.width().min(rect.height()) / 2.0;
                            painter.circle_filled(rect.center(), radius, fill);
                            painter.circle_stroke(rect.center(), radius, stroke);
                        }
                        ShapeKind::Diamond => {
                            let points = vec![
                                Pos2::new(rect.center().x, rect.min.y),
                                Pos2::new(rect.max.x, rect.center().y),
                                Pos2::new(rect.center().x, rect.max.y),
                                Pos2::new(rect.min.x, rect.center().y),
                            ];
                            painter.add(egui::Shape::convex_polygon(points, fill, stroke));
                        }
                        ShapeKind::Rect => {
                            painter.rect_filled(rect, 0.0, fill);
                            painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
                        }
                        ShapeKind::RoundedRect => {
                            let radius = shape.style.corner_radius * self.zoom as f32;
                            painter.rect_filled(rect, radius, fill);
                            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
                        }
                        ShapeKind::Terminator => {
                            let radius = rect.height() / 2.0;
                            painter.rect_filled(rect, radius, fill);
                            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
                        }
                    }

                    if !shape.text.is_empty() {
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            &shape.text,
                            egui::FontId::proportional(shape.style.font_size * self.zoom as f32),
                            color32(shape.style.stroke),
                        );
                    }
                }
                DisplayItem::Arrow(arrow) => {
                    let (sx, sy) = self.to_screen(arrow.start.x, arrow.start.y);
                    let (ex, ey) = self.to_screen(arrow.end.x, arrow.end.y);
                    let start_pos = origin + egui::vec2(sx as f32, sy as f32);
                    let end_pos = origin + egui::vec2(ex as f32, ey as f32);
                    let color = if arrow.selected {
                        accent
                    } else {
                        color32(arrow.style.stroke)
                    };
                    let stroke = Stroke::new(
                        (arrow.style.stroke_width * self.zoom as f32).max(1.0),
                        color,
                    );
                    painter.line_segment([start_pos, end_pos], stroke);
                    if arrow.arrowhead {
                        self.draw_arrow_head(painter, start_pos, end_pos, color);
                    }
                }
            }
        }
    }

    fn draw_arrow_head(&self, painter: &egui::Painter, start: Pos2, end: Pos2, color: Color32) {
        let dir = end - start;
        let len = dir.length();
        if len < 1.0 {
            return;
        }
        let unit = dir / len;
        let size = (10.0 * self.zoom as f32).clamp(4.0, 24.0);
        let normal = egui::vec2(-unit.y, unit.x);
        let base = end - unit * size;
        let left = base + normal * (size * 0.5);
        let right = base - normal * (size * 0.5);
        painter.add(egui::Shape::convex_polygon(
            vec![end, left, right],
            color,
            Stroke::NONE,
        ));
    }

    fn draw_status(&self, painter: &egui::Painter, viewport: ERect, hover: Option<Pos2>) {
        if self.connecting_from.is_some()
            && let Some(pos) = hover
        {
            painter.circle_stroke(
                pos,
                7.0,
                Stroke::new(1.5, color32(self.theme.palette.selection)),
            );
        }
        painter.text(
            viewport.right_bottom() - egui::vec2(12.0, 12.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("{:.0}%", self.zoom * 100.0),
            egui::FontId::proportional(12.0),
            color32(self.theme.palette.text_muted),
        );
    }
}

fn color32(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// 把坐标对齐到设备像素中心。1px 线落在像素边界会被左右各画半个半透明像素，
/// 看起来就像消失了。对齐到像素中心可让线完整覆盖一行像素。
fn align_to_pixel(value: f32, pixels_per_point: f64) -> f32 {
    let ppp = pixels_per_point as f32;
    if ppp <= 0.0 {
        return value;
    }
    (value * ppp).round() / ppp
}
