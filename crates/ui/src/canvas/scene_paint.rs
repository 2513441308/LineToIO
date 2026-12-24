//! 正式画布及图元绘制，不处理输入。
use super::*;
use lineto_render::{DisplayItem, SceneGeometry};

impl CanvasView {
    pub(super) fn draw_elements(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        arrow_doc: Option<&Document>,
    ) {
        self.image_textures
            .0
            .retain(|_, (data, _)| data.strong_count() != 0);
        let (scratch, preview) = self.screen_scene(session, arrow_doc);
        self.log_render(painter.ctx().cumulative_frame_nr(), session, preview);
        let selection = session.selection().ids();
        if let Some(scene) = scratch {
            self.paint_display(painter, origin, scene.display(), Some((&scene, selection)));
        } else {
            // Temporarily borrow the cache independently of image texture uploads in paint_display.
            let mut cache = std::mem::take(&mut self.scene_cache);
            cache.refresh(session);
            self.paint_display(
                painter,
                origin,
                cache.scene.display(),
                Some((&cache.scene, selection)),
            );
            self.scene_cache = cache;
        }
    }

    #[cfg(test)]
    pub(super) fn screen_display(
        &self,
        session: &Session,
        arrow_doc: Option<&Document>,
    ) -> (lineto_render::Display, bool) {
        let (scratch, preview) = self.screen_scene(session, arrow_doc);
        let scene = scratch.unwrap_or_else(|| Scene::from_document(session.doc()));
        (scene.with_selection(session.selection().ids()), preview)
    }

    fn screen_scene(
        &self,
        session: &Session,
        arrow_doc: Option<&Document>,
    ) -> (Option<Scene>, bool) {
        let other_preview = self.style_preview.is_some()
            || self.resizing.is_some()
            || self.shape_drag.is_some()
            || self.text_editor.is_open();
        let has_preview =
            other_preview || self.ink.is_some() || arrow_doc.is_some() || self.arrow_edit.is_some();
        let base_doc = arrow_doc.unwrap_or_else(|| session.doc());
        let mut preview;
        let doc = if other_preview {
            preview = base_doc.clone();
            if let Some((id, style)) = &self.style_preview
                && let Some(e) = preview.elements_mut().get_mut(*id)
            {
                e.style = style.clone();
            }
            if let Some(draft) = &self.shape_drag
                && let Some(e) = preview.elements_mut().get_mut(draft.shape_id())
                && let ElementKind::Shape { bounds, .. } = &mut e.kind
            {
                *bounds = draft.preview_bounds();
            }
            if let Some(draft) = &self.resizing
                && let Some(e) = preview.elements_mut().get_mut(draft.id())
                && let ElementKind::Shape { bounds, .. }
                | ElementKind::Image { bounds, .. }
                | ElementKind::Webpage { bounds, .. }
                | ElementKind::Frame { bounds, .. } = &mut e.kind
            {
                *bounds = draft.preview_bounds();
            }
            if let Some((id, style)) = self.text_editor.preview()
                && let Some(e) = preview.elements_mut().get_mut(id)
            {
                e.style = style;
                if let ElementKind::Shape { text, .. } | ElementKind::Text { text, .. } =
                    &mut e.kind
                {
                    text.clear();
                }
            }
            &preview
        } else {
            base_doc
        };
        (
            (other_preview || arrow_doc.is_some()).then(|| Scene::from_document(doc)),
            has_preview,
        )
    }

    pub(super) fn paint_display(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        display: &lineto_render::Display,
        formal: Option<(&Scene, &[ElementId])>,
    ) {
        let accent = color32(self.theme.palette.selection);
        let selected_set =
            formal
                .filter(|(_, selection)| selection.len() > 64)
                .map(|(_, selection)| {
                    selection
                        .iter()
                        .copied()
                        .collect::<std::collections::HashSet<_>>()
                });
        let zoom = self.zoom as f32;
        for (index, (item, clip)) in display.items.iter().zip(&display.clips).enumerate() {
            let is_selected = |legacy| {
                formal.map_or(legacy, |(scene, selection)| {
                    let id = scene.ids()[index];
                    selected_set
                        .as_ref()
                        .map_or_else(|| selection.contains(&id), |ids| ids.contains(&id))
                })
            };
            let geometry = formal.map(|(scene, _)| &scene.geometry()[index]);
            let clipped;
            let painter = if let Some(clip) = clip {
                clipped = painter.with_clip_rect(self.screen_rect(origin, *clip));
                &clipped
            } else {
                painter
            };
            match item {
                DisplayItem::Webpage {
                    id,
                    bounds,
                    source,
                    selected,
                } => {
                    self.paint_webpage(
                        painter,
                        origin,
                        *bounds,
                        source,
                        Some(*id),
                        is_selected(*selected),
                    );
                }
                DisplayItem::Frame {
                    bounds,
                    name,
                    selected,
                } => {
                    self.paint_frame(painter, origin, *bounds, name, is_selected(*selected));
                }
                DisplayItem::Image {
                    bounds,
                    data,
                    selected,
                } => {
                    self.paint_image(painter, origin, *bounds, data, Color32::WHITE);
                    if is_selected(*selected) {
                        painter.rect_stroke(
                            self.screen_rect(origin, *bounds),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                }
                DisplayItem::Stroke {
                    id,
                    points,
                    bounds,
                    style,
                    selected,
                } => {
                    if is_selected(*selected) {
                        painter.rect_stroke(
                            self.screen_rect(origin, *bounds).expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    let opacity = if matches!(&self.ink, Some(InkGesture::Eraser { draft, .. }) if draft.contains(*id))
                    {
                        0.25
                    } else {
                        1.0
                    };
                    if let Some(SceneGeometry::Brush(trace)) = geometry {
                        brush::paint_trace(
                            painter,
                            trace,
                            |p| self.paint_point(origin, *p),
                            style,
                            zoom,
                            opacity,
                        );
                    } else {
                        self.paint_stroke(painter, origin, points, style, opacity);
                    }
                }
                DisplayItem::Shape(shape) => {
                    let rect = self.screen_rect(origin, shape.bounds);
                    let fill = color32(shape.style.fill);
                    let stroke_color = color32(shape.style.stroke);
                    let stroke = Stroke::new(
                        (shape.style.stroke_width * self.zoom as f32).max(1.0),
                        stroke_color,
                    );

                    if is_selected(shape.selected) {
                        painter.rect_stroke(
                            rect.expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    if let Some(SceneGeometry::Shape(outline)) = geometry {
                        crate::shape_paint::paint_geometry(
                            painter,
                            outline,
                            |p| self.paint_point(origin, p),
                            zoom,
                            fill,
                            stroke,
                        );
                    } else {
                        crate::shape_paint::paint(
                            painter,
                            shape.kind,
                            rect,
                            shape.style.corner_radius * zoom,
                            fill,
                            stroke,
                        );
                    }

                    text_editor::paint_runs(
                        painter,
                        rect,
                        &shape.text,
                        &shape.text_runs,
                        &shape.style,
                        self.zoom as f32,
                    );
                }

                DisplayItem::Text {
                    bounds,
                    text,
                    text_runs,
                    style,
                    selected,
                    ..
                } => {
                    let rect = self.screen_rect(origin, *bounds);
                    if is_selected(*selected) {
                        painter.rect_stroke(
                            rect.expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    text_editor::paint_runs(
                        painter,
                        rect,
                        text,
                        text_runs,
                        style,
                        self.zoom as f32,
                    );
                }

                DisplayItem::Arrow(arrow) => {
                    self.paint_arrow_route(
                        painter,
                        origin,
                        &arrow.route,
                        &arrow.style,
                        is_selected(arrow.selected).then_some(accent.gamma_multiply(0.25)),
                    );
                }
            }
        }
    }

    pub(super) fn paint_webpage(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        source: &lineto_doc::WebpageSource,
        id: Option<ElementId>,
        selected: bool,
    ) {
        use crate::webpage::CardStatus;

        let rect = self.screen_rect(origin, bounds);
        let palette = self.theme.palette;
        let foreground = color32(palette.on_surface);
        let border = color32(if selected {
            palette.selection
        } else {
            palette.border
        });
        painter.rect(
            rect,
            12.0,
            color32(palette.island),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let painter = painter.with_clip_rect(rect.shrink(1.0));
        let font = crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size);
        let empty = crate::webpage::is_empty(source);
        painter
            .with_clip_rect(rect.shrink2(Vec2::new(10.0, 0.0)))
            .text(
                rect.min + Vec2::new(10.0, 7.0),
                egui::Align2::LEFT_TOP,
                if empty {
                    "网页卡片"
                } else {
                    source.label()
                },
                font.clone(),
                foreground,
            );

        let body = crate::webpage::body(rect);
        if !body.is_positive() {
            return;
        }
        painter.rect(
            body,
            9.0,
            Color32::from_rgb(30, 32, 39),
            Stroke::new(1.0, Color32::from_rgb(55, 59, 70)),
            StrokeKind::Inside,
        );

        let Some(id) = id else { return };
        if empty {
            painter.with_clip_rect(body).text(
                body.center(),
                egui::Align2::CENTER_CENTER,
                "在左侧设置网址或 HTML",
                font,
                Color32::from_rgb(231, 234, 244),
            );
            return;
        }
        let active = self.webpage.is_open(id);
        let has_url = matches!(source, lineto_doc::WebpageSource::Url { .. });
        let (primary, browser) = crate::webpage::buttons(rect, has_url);
        for (button, label) in [
            (
                Some(primary),
                if active {
                    "关闭卡片"
                } else {
                    "开启卡片"
                },
            ),
            (browser, browser.map_or("", crate::webpage::browser_label)),
        ] {
            if let Some(button) = button {
                let hover = painter
                    .ctx()
                    .pointer_hover_pos()
                    .is_some_and(|p| button.contains(p));
                painter.rect(
                    button,
                    6.0,
                    color32(if hover {
                        palette.surface_high
                    } else {
                        palette.surface_mid
                    }),
                    Stroke::new(1.0, color32(palette.border)),
                    StrokeKind::Inside,
                );
                painter.with_clip_rect(button).text(
                    button.center(),
                    egui::Align2::CENTER_CENTER,
                    label,
                    font.clone(),
                    foreground,
                );
            }
        }
        let progress = painter.ctx().animate_bool_with_time(
            egui::Id::new(("webpage_power", id)),
            active,
            0.38,
        );
        let display = painter.with_clip_rect(body.shrink(1.0));
        if progress > 0.0 && progress < 1.0 {
            let width = (progress * 2.4).min(1.0) * body.width();
            let height = ((progress - 0.37) / 0.63).max(0.0).powf(2.2) * body.height();
            let glow = Color32::from_rgb(220, 235, 255).gamma_multiply((progress * 3.0).min(1.0));
            display.rect_filled(
                ERect::from_center_size(body.center(), Vec2::new(width, height.max(2.0))),
                3.0,
                glow,
            );
        }
        let message = match self.webpage.cards.get(&id) {
            Some(CardStatus::Loading) => Some("正在加载…"),
            Some(CardStatus::Error(message)) => Some(message.as_str()),
            _ => None,
        };
        if let Some(message) = message {
            display.text(
                body.center(),
                egui::Align2::CENTER_CENTER,
                message,
                font,
                Color32::from_rgb(231, 234, 244),
            );
        }
    }

    pub(super) fn paint_frame(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        name: &str,
        selected: bool,
    ) {
        let rect = self.screen_rect(origin, bounds);
        let color = color32(if selected {
            self.theme.palette.selection
        } else {
            self.theme.palette.on_surface
        });
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
        let title = ERect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y - 22.0),
            Pos2::new(rect.max.x, rect.min.y),
        );
        painter.with_clip_rect(title).text(
            title.left_center() + Vec2::new(3.0, 0.0),
            egui::Align2::LEFT_CENTER,
            name,
            crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size),
            color,
        );
    }

    pub(super) fn paint_image(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        data: &std::sync::Arc<lineto_doc::RasterImage>,
        tint: Color32,
    ) {
        let rect = self.screen_rect(origin, bounds);
        if !painter.clip_rect().intersects(rect) {
            return;
        }
        let key = std::sync::Arc::as_ptr(data) as usize;
        let (_, texture) = self.image_textures.0.entry(key).or_insert_with(|| {
            let [width, height] = data.size().map(|side| side as usize);
            let limit = painter.ctx().input(|input| input.max_texture_side).max(1);
            let shrink = width.max(height).div_ceil(limit).max(1);
            let size = [width.div_ceil(shrink), height.div_ceil(shrink)];
            let image = if shrink == 1 {
                egui::ColorImage::from_rgba_unmultiplied(size, data.rgba())
            } else {
                let mut pixels = Vec::with_capacity(size[0] * size[1]);
                for y in (0..height).step_by(shrink) {
                    for x in (0..width).step_by(shrink) {
                        let i = (y * width + x) * 4;
                        let p = &data.rgba()[i..i + 4];
                        pixels.push(Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]));
                    }
                }
                egui::ColorImage::new(size, pixels)
            };
            (
                std::sync::Arc::downgrade(data),
                painter
                    .ctx()
                    .load_texture("canvas image", image, egui::TextureOptions::LINEAR),
            )
        });
        painter.image(
            texture.id(),
            rect,
            ERect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
    }

    fn paint_point(&self, origin: Pos2, point: Point) -> Pos2 {
        let (x, y) = self.to_screen(point.x, point.y);
        origin + egui::vec2(x as f32, y as f32)
    }

    pub(super) fn paint_stroke(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        points: &[Point],
        style: &Style,
        opacity: f32,
    ) {
        let screen = |p: &Point| {
            let (x, y) = self.to_screen(p.x, p.y);
            origin + egui::vec2(x as f32, y as f32)
        };
        brush::paint(painter, points, screen, style, self.zoom as f32, opacity);
    }
}
