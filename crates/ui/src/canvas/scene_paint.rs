//! 正式画布及图元绘制，不处理输入。
use super::*;
use lineto_render::{DisplayItem, SceneGeometry};

impl CanvasView {
    pub(super) fn draw_ink_cursor(&self, painter: &egui::Painter, pos: Pos2, tool: Tool) {
        let theme = self.theme.palette;
        let outline = Stroke::new(1.0, color32(theme.on_surface));
        let backdrop = Stroke::new(3.0, Color32::WHITE);
        match tool {
            Tool::Pen => {
                let style = match &self.ink {
                    Some(InkGesture::Pen(draft)) => draft.style(),
                    _ => &self.new_style,
                };
                let width = (style.stroke_width * self.zoom as f32).clamp(0.5, 512.0);
                if width >= 3.0 || style.brush.kind == BrushKind::Laser {
                    let ink = brush::color(style.stroke);
                    painter.circle_stroke(pos, (width * 0.5).max(2.0), backdrop);
                    painter.circle_stroke(pos, (width * 0.5).max(2.0), Stroke::new(1.0, ink));
                } else {
                    painter.circle_filled(pos, 1.8, Color32::WHITE);
                    painter.circle_filled(pos, 1.1, outline.color);
                }
                if self.ink.is_none() {
                    let center = pos + egui::vec2(11.0, -11.0);
                    painter.circle_filled(center, 10.0, Color32::WHITE);
                    crate::ui_icons::ToolbarIcon::Pen.paint(painter, center, outline.color);
                }
            }
            Tool::Eraser => {
                let radius = match self.ink {
                    Some(InkGesture::Eraser { radius, .. }) => radius,
                    _ => self.eraser_radius,
                };
                painter.circle_stroke(pos, radius, backdrop);
                painter.circle_stroke(pos, radius, outline);
                painter.circle_filled(pos, 1.0, outline.color);
            }
            Tool::Fill if painter.ctx().input(|input| input.focused) => {
                let center = pos - egui::vec2(7.0, 6.0);
                painter.circle_filled(center, 11.0, Color32::WHITE);
                crate::ui_icons::Icon::Fill.paint(painter, center, outline.color);
            }
            _ => return,
        }
        painter.ctx().set_cursor_icon(egui::CursorIcon::None);
    }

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
                    selected,
                    ..
                } => {
                    self.paint_webpage(painter, origin, *bounds, Some(*id), is_selected(*selected));
                }
                DisplayItem::Frame {
                    bounds, selected, ..
                } => {
                    self.paint_frame(painter, origin, *bounds, is_selected(*selected));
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
                    } else if let Some(points) = &shape.outline {
                        crate::shape_paint::paint_geometry(
                            painter,
                            &lineto_render::ShapeGeometry::Polygon(points.clone()),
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
        id: Option<ElementId>,
        selected: bool,
    ) {
        use crate::webpage::CardStatus;

        let rect = self.screen_rect(origin, bounds);
        let palette = self.theme.palette;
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
        let active = id.is_some_and(|id| self.webpage.is_open(id));
        let body = if active {
            crate::webpage::live_body(rect)
        } else {
            crate::webpage::body(rect)
        };
        if !body.is_positive() {
            return;
        }
        painter.rect(
            body,
            9.0,
            Color32::from_rgb(13, 15, 20),
            Stroke::new(1.0, Color32::from_rgb(46, 49, 58)),
            StrokeKind::Inside,
        );
        if active && body.top() - rect.top() >= 16.0 && body.width() >= 24.0 {
            let x = body.center().x;
            let y = (rect.top() + body.top()) / 2.0;
            let stroke = Stroke::new(1.0, color32(palette.text_muted));
            painter.hline(x - 9.0..=x + 9.0, y - 2.0, stroke);
            painter.hline(x - 9.0..=x + 9.0, y + 2.0, stroke);
        }
        if matches!(
            id.and_then(|id| self.webpage.cards.get(&id)),
            Some(CardStatus::Error(_))
        ) {
            paint_webpage_error(painter, body.shrink(1.0));
            return;
        }
        if body.width() >= 20.0 && body.height() >= 16.0 {
            let mut reflection = egui::Mesh::default();
            let top = body.top() + 2.0;
            let fade = Color32::from_rgba_unmultiplied(162, 175, 205, 25);
            reflection.colored_vertex(Pos2::new(body.left() + 8.0, top), fade);
            reflection.colored_vertex(Pos2::new(body.right() - 8.0, top), fade);
            reflection.colored_vertex(
                Pos2::new(body.right() - 2.0, body.top() + body.height() * 0.36),
                Color32::TRANSPARENT,
            );
            reflection.colored_vertex(
                Pos2::new(body.left() + 2.0, body.top() + body.height() * 0.58),
                Color32::TRANSPARENT,
            );
            reflection.add_triangle(0, 1, 2);
            reflection.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(reflection));
        }
        let Some(id) = id else { return };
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
        } else if !active {
            paint_webpage_power(&display, body);
        }
        if matches!(self.webpage.cards.get(&id), Some(CardStatus::Loading)) {
            display.text(
                body.center(),
                egui::Align2::CENTER_CENTER,
                "正在加载…",
                crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size),
                Color32::from_rgb(231, 234, 244),
            );
        }
    }

    pub(super) fn paint_frame(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        selected: bool,
    ) {
        let rect = self.screen_rect(origin, bounds);
        let color = color32(if selected {
            self.theme.palette.selection
        } else {
            self.theme.palette.on_surface
        });
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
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

    pub(super) fn paint_point(&self, origin: Pos2, point: Point) -> Pos2 {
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

fn paint_webpage_power(painter: &egui::Painter, body: ERect) {
    let radius = (body.width().min(body.height()) * 0.14).min(15.0);
    if radius < 4.0 {
        return;
    }
    let center = body.center();
    let stroke = Stroke::new(
        (radius * 0.15).clamp(1.0, 2.2),
        Color32::from_rgb(156, 172, 194),
    );
    painter.circle_filled(center, radius * 1.65, Color32::from_rgb(22, 26, 34));
    let arc = (0..=24)
        .map(|step| {
            let angle = std::f32::consts::PI * (-0.25 + 1.5 * step as f32 / 24.0);
            center + radius * Vec2::angled(angle)
        })
        .collect();
    painter.line(arc, stroke);
    painter.line_segment([center - Vec2::Y * radius, center], stroke);
}

fn paint_webpage_error(painter: &egui::Painter, screen: ERect) {
    if !screen.is_positive() || !painter.clip_rect().intersects(screen) {
        return;
    }
    let ctx = painter.ctx();
    let key = egui::Id::new("webpage_signal_noise");
    let cached = ctx.data(|data| data.get_temp::<egui::TextureHandle>(key));
    let noise = cached.unwrap_or_else(|| {
        let size = [160, 96];
        let mut seed = 31_u32;
        let pixels = (0..size[0] * size[1])
            .map(|index| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [r, g, b, _] = seed.to_be_bytes();
                let lift = if (index / size[0]) % 3 == 0 { 12 } else { 35 };
                let channel = |value: u8| lift + (value / 4) * 3;
                Color32::from_rgb(channel(r), channel(g), channel(b))
            })
            .collect();
        let texture = ctx.load_texture(
            "webpage signal noise",
            egui::ColorImage::new(size, pixels),
            egui::TextureOptions::NEAREST_REPEAT,
        );
        ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
        texture
    });
    let uv = ERect::from_min_size(Pos2::ZERO, screen.size() / (noise.size_vec2() * 2.0));
    painter.add(
        egui::epaint::RectShape::filled(screen, 8.0, Color32::WHITE).with_texture(noise.id(), uv),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webpage_error_texture_contains_color_noise() -> Result<(), &'static str> {
        let ctx = egui::Context::default();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let screen = ERect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 240.0));
            paint_webpage_error(ui.painter(), screen);
        });
        let texture = ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("webpage_signal_noise")))
            .ok_or("缺少花屏纹理")?;
        let delta = output
            .textures_delta
            .set
            .get(&texture.id())
            .and_then(|updates| updates.first())
            .ok_or("缺少花屏像素")?;
        let egui::ImageData::Color(image) = &delta.image;
        assert!(
            image
                .pixels
                .iter()
                .filter(|p| p.r().abs_diff(p.b()) > 32)
                .count()
                > 1000
        );
        output.drop_without_applying_deltas();
        Ok(())
    }

    #[test]
    fn formal_export_ignores_selection_laser_and_unconfirmed_text()
    -> Result<(), Box<dyn std::error::Error>> {
        use lineto_io::export::{self, Format};
        use lineto_render::export::{ExportScene, Options};
        let mut session = Session::new();
        session.load(match std::env::var_os("LINETO_TEST_MIXED_DOCUMENT") {
            Some(path) => lineto_io::open(std::path::Path::new(&path))?,
            None => lineto_io::json::from_str(include_str!("../../../io/tests/fixtures/v7.lto"))?,
        });
        let first = session
            .doc()
            .elements()
            .iter()
            .next()
            .ok_or("empty fixture")?
            .id;
        let fonts =
            lineto_render::text_layout::FontSet::new([lineto_render::text_layout::FontFace {
                family: lineto_doc::FontFamily::Installed("Noto Sans SC".into()),
                weight: lineto_doc::FontWeight::Normal,
                bytes: std::sync::Arc::from(
                    &include_bytes!("../../../../assets/fonts/NotoSansSC-Regular.otf")[..],
                ),
                index: 0,
            }])
            .map_err(|error| format!("fixture font: {error:?}"))?;
        let export = |session: &Session| -> Result<_, Box<dyn std::error::Error>> {
            let formal = lineto_render::Scene::from_document(session.doc());
            // The only face in this fixture is bundled Noto Sans SC (OFL).
            let scene = ExportScene::prepare(&formal, Some(&fonts), |_| true)?;
            let options = Options {
                background: [0; 4],
                ..Default::default()
            };
            Ok([
                export::encode(&scene, options, Format::Png)?
                    .bytes()
                    .to_vec(),
                export::encode(&scene, options, Format::Svg)?
                    .bytes()
                    .to_vec(),
            ])
        };
        let baseline = export(&session)?;
        let version = session.doc_version();
        let mut canvas = CanvasView::new();
        session.selection_mut().set(vec![first]);
        canvas.laser.push_back(LaserTrail {
            points: vec![Point::new(160.0, 180.0), Point::new(300.0, 180.0)],
            style: Style {
                stroke: [240, 53, 71, 255],
                ..Style::default()
            },
            released_at: 1.0,
        });
        canvas.text_editor.begin(
            None,
            Rect::new(90.0, 100.0, 300.0, 160.0),
            "unconfirmed drawing draft".into(),
            Style::default(),
        );
        assert!(canvas.text_editor.is_open() && !canvas.laser.is_empty());
        assert_eq!(session.selection().ids(), &[first]);
        assert_eq!(export(&session)?, baseline);
        assert_eq!(session.doc_version(), version);
        assert!(!session.has_unsaved_changes());
        Ok(())
    }
}
