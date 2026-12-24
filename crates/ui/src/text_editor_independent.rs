//! Explicit B4 verification adapter. Never selected by the normal app, even with the feature on.
//! Native TextEdit retains input, IME composition and local history; this adapter takes over
//! pointer placement and the visible glyphs/selection/caret outside active composition.
use super::{TextEditor, text_color};
use egui::text::CCursor;
use lineto_doc::{Style, TextRun};
use lineto_engine::Session;
use lineto_geom::{Point, Rect};
use lineto_render::text_layout::{
    Affinity, FontSet, LayoutError, LayoutRequest, TextCaret, TextDirection, TextLayout, layout,
};

pub(super) struct Backend(pub(super) FontSet);

pub(super) struct PlacedLayout {
    content: egui::Rect,
    origin: egui::Pos2,
    zoom: f32,
    layout: TextLayout,
}

impl PlacedLayout {
    fn rect(&self, r: Rect) -> egui::Rect {
        egui::Rect::from_min_max(
            self.point(Point::new(r.min_x, r.min_y)),
            self.point(Point::new(r.max_x, r.max_y)),
        )
    }
    fn point(&self, p: Point) -> egui::Pos2 {
        self.origin + egui::vec2(p.x as f32, p.y as f32) * self.zoom
    }
    fn hit(&self, p: egui::Pos2) -> Option<TextCaret> {
        let delta = (p - self.origin) / self.zoom;
        self.layout
            .hit_test(Point::new(delta.x.into(), delta.y.into()))
    }
    fn pointer_bounds(&self) -> egui::Rect {
        let logical = self
            .layout
            .lines
            .iter()
            .map(|l| self.rect(l.bounds))
            .fold(self.content, egui::Rect::union);
        self.layout
            .ink_bounds
            .map_or(logical, |r| logical.union(self.rect(r)))
    }
}

impl Backend {
    pub(super) fn prepare(
        &self,
        content: egui::Rect,
        text: &str,
        runs: &[TextRun],
        style: &Style,
        zoom: f32,
    ) -> Result<PlacedLayout, LayoutError> {
        if !zoom.is_finite() || zoom <= 0.0 || !content.is_finite() {
            return Err(LayoutError::InvalidRequest);
        }
        let width = f64::from((content.width() / zoom).max(0.01));
        let height = f64::from(content.height() / zoom);
        let layout = layout(
            &self.0,
            LayoutRequest {
                text,
                runs,
                style,
                width: Some(width),
                direction: TextDirection::Auto,
                line_height: None,
            },
        )?;
        let offset = layout.origin_in(Rect::new(0.0, 0.0, width, height), style.vertical_align);
        Ok(PlacedLayout {
            content,
            layout,
            zoom,
            origin: content.min + egui::vec2(offset.x as f32, offset.y as f32) * zoom,
        })
    }

    fn paint_finished(&self, painter: &egui::Painter, placed: &PlacedLayout, style: &Style) {
        // Only a diagnostic renderer: bounded, unhinted, nonzero-winding scan strips. It draws
        // the actual resolved glyphs, including holes, from the same layout used for the caret.
        // Do not use this as the B5 raster/export implementation or as a DPI/pixel quality oracle.
        let mut mesh = egui::Mesh::default();
        let step = 1.0 / f64::from(painter.pixels_per_point());
        let color = text_color(style);
        let clip = painter.clip_rect();
        for glyph in placed.layout.lines.iter().flat_map(|l| &l.glyphs) {
            let Some(ink) = glyph
                .ink_bounds
                .map(|b| placed.rect(b).intersect(clip))
                .filter(|r| r.is_positive())
            else {
                continue;
            };
            let Ok(Some(outline)) = self.0.glyph_outline(glyph) else {
                continue;
            };
            let Ok(contours) = outline.flatten(step * 0.25 / f64::from(placed.zoom), 4_096) else {
                continue;
            };
            let edges: Vec<_> = contours
                .iter()
                .flat_map(|c| {
                    c.windows(2)
                        .map(|v| (placed.point(v[0]), placed.point(v[1])))
                })
                .collect();
            let count = (f64::from(ink.height()) / step).ceil().min(2048.0) as usize;
            let mut hits = Vec::new();
            for row in 0..count {
                let top = f64::from(ink.top()) + row as f64 * step;
                let bottom = (top + step).min(f64::from(ink.bottom()));
                let sample = ((top + bottom) * 0.5) as f32;
                hits.clear();
                for &(a, b) in &edges {
                    if (a.y <= sample && sample < b.y) || (b.y <= sample && sample < a.y) {
                        let x = a.x + (b.x - a.x) * (sample - a.y) / (b.y - a.y);
                        hits.push((x, if a.y < b.y { 1 } else { -1 }));
                    }
                }
                hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let (mut winding, mut prev) = (0, 0.0_f32);
                for &(x, dir) in &hits {
                    let left = prev.max(ink.left());
                    let right = x.min(ink.right());
                    if winding != 0 && right > left {
                        mesh.add_colored_rect(
                            egui::Rect::from_min_max(
                                egui::pos2(left, top as f32),
                                egui::pos2(right, bottom as f32),
                            ),
                            color,
                        );
                    }
                    prev = x;
                    winding += dir;
                }
            }
        }
        if !mesh.indices.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
    }

    pub(super) fn show_edit(
        &self,
        ui: &mut egui::Ui,
        native: &egui::text_edit::TextEditOutput,
        placed: &PlacedLayout,
        style: &Style,
    ) -> Option<std::ops::Range<usize>> {
        let pointer = ui.interact(
            placed.pointer_bounds(),
            native.response.id.with("independent-pointer"),
            egui::Sense::click_and_drag(),
        );
        if pointer.hovered() {
            ui.set_cursor_icon(egui::CursorIcon::Text);
        }
        let mut range = native.cursor_range.unwrap_or_default();
        if (pointer.clicked() || pointer.dragged() || pointer.drag_started())
            && let Some(pos) = pointer.interact_pointer_pos()
            && let Some(hit) = placed.hit(pos)
        {
            let cursor = CCursor {
                index: hit.scalar.into(),
                prefer_next_row: hit.affinity == Affinity::Downstream,
            };
            if pointer.drag_started() {
                let press = ui.input(|i| i.pointer.press_origin());
                if let Some(anchor) = press.and_then(|p| placed.hit(p)) {
                    range.secondary = CCursor::new(anchor.scalar);
                }
            } else if pointer.clicked() && !ui.input(|i| i.modifiers.shift) {
                range.secondary = cursor;
            }
            range.primary = cursor;
            range.h_pos = None;
            native.response.request_focus();
            let mut state = native.state.clone();
            state.cursor.set_char_range(Some(range));
            state.store(ui.ctx(), native.response.id);
        }
        let selected = range.as_sorted_char_range();
        let scalars = usize::from(selected.start)..usize::from(selected.end);
        if native.response.has_focus() {
            for r in placed.layout.selection_rects(scalars.clone()) {
                ui.painter()
                    .rect_filled(placed.rect(r), 0.0, ui.visuals().selection.bg_fill);
            }
        }
        self.paint_finished(ui.painter(), placed, style);
        if native.response.has_focus() {
            let affinity = if range.primary.prefer_next_row {
                Affinity::Downstream
            } else {
                Affinity::Upstream
            };
            if let Some(bounds) = placed.layout.caret_rect(TextCaret {
                scalar: range.primary.index.into(),
                affinity,
            }) {
                let r = placed.rect(bounds);
                ui.painter().line_segment(
                    [r.left_top(), r.left_bottom()],
                    ui.visuals().selection.stroke,
                );
                let global = ui
                    .ctx()
                    .layer_transform_to_global(ui.layer_id())
                    .unwrap_or_default();
                ui.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: egui::IMEPurpose::Normal,
                        rect: global * placed.content,
                        cursor_rect: global * r,
                        should_interrupt_composition: false,
                    })
                });
            }
        }
        (!scalars.is_empty()).then_some(scalars)
    }
}

impl TextEditor {
    fn show_at_independent(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        outer: egui::Rect,
        zoom: f32,
        backend: &Backend,
    ) {
        self.show_at_impl(ctx, session, outer, zoom, Some(backend));
    }
}

#[test]
fn independent_finished_and_editing_share_glyphs_and_pointer_selection_and_cancel()
-> Result<(), String> {
    use lineto_doc::{FontFamily, FontWeight, TextAlign};
    use lineto_render::text_layout::FontFace;
    let family = FontFamily::Installed("Inter".into());
    let backend = Backend(
        FontSet::new(
            [
                (
                    family.clone(),
                    &include_bytes!("../../../assets/fonts/Inter-Regular.ttf")[..],
                ),
                (
                    FontFamily::Sans,
                    &include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf")[..],
                ),
            ]
            .map(|(family, bytes)| FontFace {
                family,
                weight: FontWeight::Normal,
                bytes: std::sync::Arc::from(bytes),
                index: 0,
            }),
        )
        .map_err(|e| format!("{e:?}"))?,
    );
    let ctx = egui::Context::default();
    let style = Style {
        font_family: family,
        font_size: 24.0,
        text_align: TextAlign::Left,
        ..Style::default()
    };
    let text = "中 e\u{301} A\n字";
    let outer = egui::Rect::from_min_size(egui::pos2(50.0, 50.0), egui::vec2(152.0, 48.0));
    let content = outer.shrink(crate::fonts::TEXT_PADDING);
    let placed = backend
        .prepare(content, text, &[], &style, 1.0)
        .map_err(|e| format!("{e:?}"))?;
    assert!(placed.layout.height > f64::from(content.height()));
    let mut editor = TextEditor::default();
    let mut session = Session::new();
    let rect = Rect::new(50.0, 50.0, 202.0, 98.0);
    editor.begin(None, rect, text.into(), style.clone());
    let raw = |events| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(500., 400.),
        )),
        events,
        ..Default::default()
    };
    let meshes = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Mesh(m) => Some(m.as_ref().clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let normal = ctx.run_ui(raw(vec![]), |ui| {
        backend.paint_finished(ui.painter(), &placed, &style)
    });
    let expected = meshes(&normal);
    normal.drop_without_applying_deltas();
    assert_eq!(expected.len(), 1);
    let render = |editor: &mut TextEditor, session: &mut Session, events| {
        ctx.run_ui(raw(events), |_| {
            editor.show_at_independent(&ctx, session, outer, 1.0, &backend)
        })
    };
    // Allow egui Area's native fade-in to finish before comparing colors.
    for _ in 0..18 {
        render(&mut editor, &mut session, vec![]).drop_without_applying_deltas();
    }
    let editing = render(&mut editor, &mut session, vec![]);
    assert!(
        meshes(&editing) == expected,
        "settled editing glyph mesh differs from finished paint"
    );
    editing.drop_without_applying_deltas();
    let cluster = placed.layout.lines[0]
        .clusters
        .iter()
        .find(|c| c.scalars == (2..4))
        .ok_or("combining cluster absent")?;
    let y = placed.layout.lines[0].bounds.center().y;
    let a = placed.point(Point::new(
        cluster.x.start + (cluster.x.end - cluster.x.start) * 0.1,
        y,
    ));
    let b = placed.point(Point::new(
        cluster.x.start + (cluster.x.end - cluster.x.start) * 0.9,
        y,
    ));
    let button = |pos, pressed, modifiers| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers,
    };
    for events in [
        vec![
            egui::Event::PointerMoved(a),
            button(a, true, egui::Modifiers::NONE),
        ],
        vec![button(a, false, egui::Modifiers::NONE)],
    ] {
        render(&mut editor, &mut session, events).drop_without_applying_deltas();
    }
    let shift = egui::Modifiers::SHIFT;
    for events in [
        vec![
            egui::Event::ModifiersChanged(shift),
            egui::Event::PointerMoved(b),
            button(b, true, shift),
        ],
        vec![button(b, false, shift)],
        vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)],
    ] {
        render(&mut editor, &mut session, events).drop_without_applying_deltas();
    }
    assert_eq!(
        editor.draft.as_ref().and_then(|d| d.selection.clone()),
        Some(2..4)
    );
    let out = render(&mut editor, &mut session, vec![]);
    let caret = out
        .platform_output
        .ime
        .as_ref()
        .ok_or("independent preview failed to publish caret")?
        .cursor_rect;
    let expected_caret = placed
        .layout
        .caret_rect(TextCaret {
            scalar: 4,
            affinity: Affinity::Upstream,
        })
        .ok_or("layout caret absent")?;
    assert_eq!(caret, placed.rect(expected_caret));
    out.drop_without_applying_deltas();
    let before = session.doc_version();
    render(
        &mut editor,
        &mut session,
        vec![egui::Event::Text("测".into())],
    )
    .drop_without_applying_deltas();
    assert_eq!(
        editor.draft.as_ref().map(|d| d.text.as_str()),
        Some("中 测 A\n字")
    );
    let escape = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    render(&mut editor, &mut session, vec![escape]).drop_without_applying_deltas();
    assert!(!editor.is_open());
    assert!(session.doc().is_empty());
    assert_eq!(session.doc_version(), before);

    editor.begin(None, rect, text.into(), style.clone());
    editor.request(super::TextAction::Accept);
    render(&mut editor, &mut session, vec![]).drop_without_applying_deltas();
    assert!(!editor.is_open());
    let committed = session
        .doc()
        .elements()
        .iter()
        .next()
        .ok_or("text not committed")?;
    let lineto_doc::ElementKind::Text {
        text: stored,
        text_runs,
        ..
    } = &committed.kind
    else {
        return Err("expected text element".into());
    };
    assert_eq!(stored, text);
    let saved_layout = backend
        .prepare(content, stored, text_runs, &committed.style, 1.0)
        .map_err(|e| format!("{e:?}"))?;
    assert_eq!(saved_layout.layout, placed.layout);
    assert_eq!(saved_layout.origin, placed.origin);
    session.undo();
    assert!(session.doc().is_empty());
    assert!(!session.history().can_undo());
    Ok(())
}
