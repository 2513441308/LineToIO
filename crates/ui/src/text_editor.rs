//! 明确确认/取消的原生多行文字草稿，编辑期间不修改文档。
use lineto_doc::{ElementId, Style, TextAlign};
use lineto_engine::{Command, Session};
use lineto_geom::Rect;

#[derive(Debug)]
struct Draft {
    target: Option<ElementId>,
    bounds: Rect,
    text: String,
    style: Style,
    focus: bool,
    composing: bool,
}
#[derive(Debug, Default)]
pub(crate) struct TextEditor {
    draft: Option<Draft>,
    action: TextAction,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum TextAction {
    #[default]
    None,
    Accept,
    Cancel,
}

impl TextEditor {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn begin(&mut self, target: Option<ElementId>, bounds: Rect, text: String, style: Style) {
        if self.draft.is_none() {
            self.draft = Some(Draft {
                target,
                bounds,
                text,
                style,
                focus: true,
                composing: false,
            });
        }
    }
    fn cancel(&mut self) {
        self.draft = None;
    }
    fn confirm(&mut self, session: &mut Session) {
        if let Some(d) = self.draft.take() {
            if let Some(id) = d.target {
                session.execute(Command::EditText {
                    id,
                    text: d.text,
                    style: d.style,
                });
            } else {
                session.execute(Command::AddText {
                    bounds: d.bounds,
                    text: d.text,
                    style: d.style,
                });
            }
        }
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.draft.as_ref().map(|d| d.bounds)
    }
    pub fn paint_suspended(&self, painter: &egui::Painter, bounds: egui::Rect, zoom: f32) {
        if let Some(d) = &self.draft {
            paint(painter, bounds, &d.text, d.style, zoom);
        }
    }
    pub fn properties_mut(&mut self) -> Option<(Option<ElementId>, &mut Style)> {
        self.draft.as_mut().map(|d| (d.target, &mut d.style))
    }
    pub fn preview(&self) -> Option<(ElementId, Style)> {
        self.draft
            .as_ref()
            .and_then(|d| d.target.map(|id| (id, d.style)))
    }
    pub fn request(&mut self, action: TextAction) {
        if !matches!(action, TextAction::None) {
            self.action = action;
        }
    }
    #[cfg(test)]
    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session) {
        if let Some(b) = self.bounds() {
            self.show_at(
                ctx,
                session,
                egui::Rect::from_min_max(
                    egui::pos2(b.min_x as f32, b.min_y as f32),
                    egui::pos2(b.max_x as f32, b.max_y as f32),
                ),
                1.0,
            );
        }
    }
    pub fn show_at(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        outer: egui::Rect,
        zoom: f32,
    ) {
        let Some(d) = &mut self.draft else {
            return;
        };
        let mut composing_this_frame = d.composing;
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        d.composing = !text.is_empty();
                        composing_this_frame |= d.composing;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                        d.composing = false;
                        composing_this_frame = true;
                    }
                    _ => {}
                }
            }
        });
        let (accept, cancel) = ctx.input(|i| {
            (
                !composing_this_frame
                    && ((i.modifiers.ctrl && i.key_pressed(egui::Key::Enter))
                        || matches!(self.action, TextAction::Accept)),
                (!composing_this_frame && i.key_pressed(egui::Key::Escape))
                    || matches!(self.action, TextAction::Cancel),
            )
        });
        if accept {
            ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL, egui::Key::Enter);
            });
        }
        if cancel {
            ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            });
        }
        let content = outer.shrink(8.0 * zoom);
        let style = d.style;
        egui::Area::new(egui::Id::new("inline_text_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(content.min)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(content));
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                    layout(ui.painter(), text.as_str(), style, zoom, width)
                };
                let out = egui::TextEdit::multiline(&mut d.text)
                    .id(egui::Id::new("document_text_draft"))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(crate::fonts::font_id(style, zoom))
                    .text_color(text_color(style))
                    .desired_width(content.width())
                    .desired_rows(1)
                    .min_size(content.size())
                    .horizontal_align(horizontal(style))
                    .vertical_align(egui::Align::Center)
                    .layouter(&mut layouter)
                    .show(ui);
                // 原位编辑器的正文已由 TextEdit 自己画出；粗体只需补叠层。
                crate::fonts::paint_bold_overlay(
                    ui.painter(),
                    out.galley_pos,
                    &out.galley,
                    style,
                    text_color(style),
                    zoom,
                );
                if d.focus {
                    out.response.request_focus();
                    d.focus = false;
                }
            });
        self.action = TextAction::None;
        if cancel || accept {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new("document_text_draft")));
        }
        if cancel {
            self.cancel();
        } else if accept {
            self.confirm(session);
        }
    }
}

pub(super) fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    style: Style,
    zoom: f32,
) {
    if text.is_empty() {
        return;
    }
    let rect = rect.shrink(8.0 * zoom);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let color = text_color(style);
    let galley = layout(painter, text, style, zoom, rect.width());
    let x = match style.text_align {
        TextAlign::Left => rect.min.x - galley.rect.min.x,
        TextAlign::Center => rect.center().x - galley.rect.center().x,
        TextAlign::Right => rect.max.x - galley.rect.max.x,
    };
    let clipped = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    crate::fonts::paint_galley(
        &clipped,
        egui::pos2(
            x,
            rect.min.y + ((rect.height() - galley.size().y) / 2.0).max(0.0),
        ),
        galley,
        style,
        color,
        zoom,
    );
}

fn horizontal(style: Style) -> egui::Align {
    match style.text_align {
        TextAlign::Left => egui::Align::LEFT,
        TextAlign::Center => egui::Align::Center,
        TextAlign::Right => egui::Align::RIGHT,
    }
}
fn text_color(style: Style) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        style.text_color[0],
        style.text_color[1],
        style.text_color[2],
        style.text_color[3],
    )
}
fn layout(
    painter: &egui::Painter,
    text: &str,
    style: Style,
    zoom: f32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        crate::fonts::font_id(style, zoom),
        text_color(style),
        width,
    );
    job.halign = horizontal(style);
    painter.layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_text_input_stays_draft_until_confirmed_and_cancel_is_empty() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut s = lineto_engine::Session::new();
        editor.begin(
            None,
            lineto_geom::Rect::new(10.0, 20.0, 170.0, 100.0),
            String::new(),
            lineto_doc::Style::default(),
        );
        let raw = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(640.0, 400.0),
            )),
            events,
            ..Default::default()
        };
        for events in [
            vec![],
            vec![egui::Event::Text("中文 English\n第二行".into())],
        ] {
            ctx.run_ui(raw(events), |_| {
                editor.show(&ctx, &mut s);
            })
            .drop_without_applying_deltas();
        }
        assert!(s.doc().is_empty());
        assert_eq!(
            editor.draft.as_ref().map(|d| d.text.as_str()),
            Some("中文 English\n第二行")
        );
        editor.confirm(&mut s);
        assert_eq!(s.doc().elements().len(), 1);
        s.undo();
        assert!(s.doc().is_empty());
        editor.begin(
            None,
            lineto_geom::Rect::new(0.0, 0.0, 160.0, 80.0),
            String::new(),
            lineto_doc::Style::default(),
        );
        editor.cancel();
        assert!(s.history().can_redo());
    }
    #[test]
    fn editor_target_is_stable_and_composition_does_not_confirm() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut s = Session::new();
        s.execute(Command::AddShape {
            kind: lineto_doc::ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 160.0, 100.0),
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        editor.begin(
            Some(id),
            Rect::default(),
            "original".into(),
            Style::default(),
        );
        editor.begin(
            None,
            Rect::default(),
            "wrong target".into(),
            Style::default(),
        );
        let run =
            |editor: &mut TextEditor, s: &mut Session, mut events: Vec<egui::Event>, modifiers| {
                events.insert(0, egui::Event::ModifiersChanged(modifiers));
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(640.0, 400.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |_| editor.show(&ctx, s),
                )
                .drop_without_applying_deltas();
            };
        run(&mut editor, &mut s, vec![], egui::Modifiers::NONE);
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL,
        };
        run(
            &mut editor,
            &mut s,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: "zhong".into(),
                    active_range_chars: None,
                }),
                enter.clone(),
            ],
            egui::Modifiers::CTRL,
        );
        assert!(editor.is_open());
        assert_eq!(s.doc().elements().len(), 1);
        run(
            &mut editor,
            &mut s,
            vec![egui::Event::Ime(egui::ImeEvent::Commit("中".into()))],
            egui::Modifiers::NONE,
        );
        run(&mut editor, &mut s, vec![enter], egui::Modifiers::CTRL);
        assert!(!editor.is_open());
        assert_eq!(s.doc().elements().len(), 1);
        assert!(
            matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{text,..}) if !text.contains("wrong target") && !text.ends_with('\n'))
        );
    }
    #[test]
    fn text_tool_opens_a_draft_and_does_not_pan_while_editing() {
        use super::super::{CanvasView, Tool, Toolbar};
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        let mut s = Session::new();
        let pos = egui::pos2(350.0, 240.0);
        let run = |v: &mut CanvasView, s: &mut Session, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 400.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::no_frame()
                        .show(ui, |ui| v.show(ui, s, &mut Toolbar { active: Tool::Text }));
                },
            )
            .drop_without_applying_deltas();
        };
        run(&mut v, &mut s, vec![]);
        let btn = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        run(
            &mut v,
            &mut s,
            vec![egui::Event::PointerMoved(pos), btn(true)],
        );
        run(&mut v, &mut s, vec![btn(false)]);
        assert!(v.text_editor.is_open());
        assert!(s.doc().is_empty());
        run(&mut v, &mut s, vec![]);
        run(
            &mut v,
            &mut s,
            vec![
                egui::Event::Text("中文 T V 空格".into()),
                egui::Event::PointerMoved(pos + egui::vec2(30.0, 10.0)),
            ],
        );
        assert_eq!((v.offset_x, v.offset_y), (0.0, 0.0));
        assert!(s.doc().is_empty());
        v.text_editor.confirm(&mut s);
        assert!(
            matches!(s.doc().elements().iter().next().map(|e|&e.kind),Some(lineto_doc::ElementKind::Text{bounds,text}) if *bounds==Rect::new(350.0,240.0,510.0,320.0) && text=="中文 T V 空格")
        );
    }

    #[test]
    fn displayed_text_wraps_with_width_and_uses_its_own_color() {
        let ctx = egui::Context::default();
        let mut row_counts = Vec::new();
        for width in [90.0, 300.0] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                paint(
                    ui.painter(),
                    egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(width, 200.0)),
                    "English text wraps within its shape without resizing the font",
                    Style {
                        text_color: [20, 130, 30, 255],
                        stroke: [220, 0, 0, 255],
                        ..Default::default()
                    },
                    1.0,
                );
            });
            out.textures_delta.clear();
            let rows = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        assert_eq!(t.fallback_color, egui::Color32::from_rgb(20, 130, 30));
                        Some(t.galley.rows.len())
                    }
                    _ => None,
                })
                .unwrap_or_default();
            row_counts.push(rows);
            out.drop_without_applying_deltas();
        }
        assert!(row_counts[0] > row_counts[1] && row_counts[1] > 0);
    }
    #[test]
    fn shape_text_is_centered_as_a_whole_for_single_and_multiple_lines() {
        let ctx = egui::Context::default();
        for zoom in [0.5, 1.0, 2.0] {
            for text in ["Centered", "First line\nSecond line"] {
                let rect = egui::Rect::from_min_size(
                    egui::pos2(100.0, 120.0),
                    egui::vec2(240.0 * zoom, 160.0 * zoom),
                );
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    paint(ui.painter(), rect, text, Style::default(), zoom)
                });
                out.textures_delta.clear();
                let center = out.shapes.iter().find_map(|c| match &c.shape {
                    egui::Shape::Text(t) => Some(t.pos + t.galley.rect.center().to_vec2()),
                    _ => None,
                });
                assert!(
                    center.is_some_and(|p| (p - rect.center()).length() < 0.1),
                    "文字整体必须在图形中心，而非顶部: {center:?} vs {:?}",
                    rect.center()
                );
                out.drop_without_applying_deltas();
            }
        }
    }
    #[test]
    fn editor_is_inside_shape_and_has_no_detached_text_window() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut s = Session::new();
        let rect = egui::Rect::from_min_max(egui::pos2(300.0, 180.0), egui::pos2(540.0, 340.0));
        editor.begin(
            None,
            Rect::new(300.0, 180.0, 540.0, 340.0),
            "Centered\ninline".into(),
            Style::default(),
        );
        for _ in 0..3 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800.0, 600.0),
                    )),
                    ..Default::default()
                },
                |_| editor.show(&ctx, &mut s),
            )
            .drop_without_applying_deltas();
        }
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..Default::default()
            },
            |_| editor.show(&ctx, &mut s),
        );
        out.textures_delta.clear();
        assert!(
            !out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="文字编辑")),
            "不应有脱离图形的文字编辑窗口"
        );
        let response = ctx.read_response(egui::Id::new("document_text_draft"));
        assert!(
            response
                .is_some_and(|r| rect.contains_rect(r.rect)
                    && (r.rect.center() - rect.center()).length() < 1.0),
            "输入控件必须位于图形内容区域"
        );
        let center = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "Centered\ninline" => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            _ => None,
        });
        assert!(
            center.is_some_and(|p| (p - rect.center()).length() < 1.0),
            "编辑文字与成品必须同心: {center:?}"
        );
        out.drop_without_applying_deltas();
    }
    #[test]
    fn inline_font_and_color_draft_cancel_or_commit_preserves_target_and_history() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut s = Session::new();
        s.execute(Command::AddShape {
            kind: lineto_doc::ShapeKind::Rect,
            bounds: Rect::new(300.0, 100.0, 540.0, 260.0),
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        let original = s.doc().elements().get(id).cloned();
        editor.begin(
            Some(id),
            Rect::new(300.0, 100.0, 540.0, 260.0),
            "draft".into(),
            Style::default(),
        );
        if let Some((_, style)) = editor.properties_mut() {
            style.font_size = 30.0;
            style.text_color = [200, 40, 10, 255];
        }
        editor.request(TextAction::Cancel);
        ctx.run_ui(egui::RawInput::default(), |_| editor.show(&ctx, &mut s))
            .drop_without_applying_deltas();
        assert!(!editor.is_open());
        assert_eq!(s.doc().elements().get(id).cloned(), original);
        editor.begin(
            Some(id),
            Rect::new(300.0, 100.0, 540.0, 260.0),
            "confirmed".into(),
            Style::default(),
        );
        if let Some((_, style)) = editor.properties_mut() {
            style.font_size = 30.0;
            style.text_color = [200, 40, 10, 255];
        }
        editor.request(TextAction::Accept);
        ctx.run_ui(egui::RawInput::default(), |_| editor.show(&ctx, &mut s))
            .drop_without_applying_deltas();
        assert!(!editor.is_open());
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.font_size),
            Some(30.0)
        );
        s.undo();
        assert_eq!(s.doc().elements().get(id).cloned(), original);
        s.redo();
        assert!(
            matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{text,..}) if text=="confirmed")
        );
    }
    #[test]
    fn editing_and_final_layout_match_at_multiple_zoom_and_alignment_values() {
        for zoom in [0.5, 1.0, 2.0] {
            for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                let ctx = egui::Context::default();
                let mut editor = TextEditor::default();
                let mut session = Session::new();
                let outer = egui::Rect::from_min_size(
                    egui::pos2(260.0, 150.0),
                    egui::vec2(240.0 * zoom, 160.0 * zoom),
                );
                let style = Style {
                    text_align: align,
                    font_size: 20.0,
                    ..Default::default()
                };
                let text = "First line\nSecond line";
                editor.begin(None, Rect::default(), text.into(), style);
                for _ in 0..2 {
                    ctx.run_ui(egui::RawInput::default(), |_| {
                        editor.show_at(&ctx, &mut session, outer, zoom)
                    })
                    .drop_without_applying_deltas();
                }
                let mut editing = ctx.run_ui(egui::RawInput::default(), |_| {
                    editor.show_at(&ctx, &mut session, outer, zoom)
                });
                editing.textures_delta.clear();
                let actual = editing.shapes.iter().find_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.rect.min.to_vec2())
                    }
                    _ => None,
                });
                editing.drop_without_applying_deltas();
                let mut final_output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    paint(ui.painter(), outer, text, style, zoom)
                });
                final_output.textures_delta.clear();
                let expected = final_output.shapes.iter().find_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.rect.min.to_vec2())
                    }
                    _ => None,
                });
                final_output.drop_without_applying_deltas();
                assert!(
                    actual
                        .zip(expected)
                        .is_some_and(|(a, b)| (a - b).length() < 1.0),
                    "编辑/显示文字坐标不一致: {align:?} zoom {zoom}: {actual:?} vs {expected:?}"
                );
            }
        }
    }
    #[test]
    fn more_menu_action_survives_next_frame_without_a_new_action() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut s = Session::new();
        editor.begin(
            None,
            Rect::new(300.0, 100.0, 500.0, 200.0),
            "keep".into(),
            Style::default(),
        );
        editor.request(TextAction::Accept);
        editor.request(TextAction::None);
        ctx.run_ui(egui::RawInput::default(), |_| editor.show(&ctx, &mut s))
            .drop_without_applying_deltas();
        assert!(!editor.is_open());
        assert_eq!(s.doc().elements().len(), 1);
    }
}
