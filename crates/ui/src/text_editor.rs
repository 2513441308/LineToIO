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
                session.execute(Command::SetText { id, text: d.text });
            } else {
                session.execute(Command::AddText {
                    bounds: d.bounds,
                    text: d.text,
                    style: d.style,
                });
            }
        }
    }
    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session) {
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
        let (mut accept, mut cancel) = ctx.input(|i| {
            (
                !composing_this_frame && i.modifiers.ctrl && i.key_pressed(egui::Key::Enter),
                !composing_this_frame && i.key_pressed(egui::Key::Escape),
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
        egui::Window::new("文字编辑")
            .id(egui::Id::new("text_editor_window"))
            .default_width(300.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(
                    d.target
                        .map_or_else(|| "新建文字".into(), |id| format!("对象 #{}", id.0)),
                );
                let out = egui::TextEdit::multiline(&mut d.text)
                    .id(egui::Id::new("document_text_draft"))
                    .desired_width(f32::INFINITY)
                    .desired_rows(5)
                    .show(ui);
                if d.focus {
                    out.response.request_focus();
                    d.focus = false;
                }
                ui.small("Enter 换行 · Ctrl+Enter 完成 · Escape 取消");
                ui.horizontal(|ui| {
                    accept |= ui
                        .add_enabled(!composing_this_frame, egui::Button::new("完成"))
                        .clicked();
                    cancel |= ui.button("取消").clicked();
                });
            });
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
    let color = egui::Color32::from_rgba_unmultiplied(
        style.text_color[0],
        style.text_color[1],
        style.text_color[2],
        style.text_color[3],
    );
    let mut job = egui::text::LayoutJob::simple(
        text.to_owned(),
        egui::FontId::proportional(style.font_size * zoom),
        color,
        rect.width(),
    );
    job.halign = match style.text_align {
        TextAlign::Left => egui::Align::LEFT,
        TextAlign::Center => egui::Align::Center,
        TextAlign::Right => egui::Align::RIGHT,
    };
    let galley = painter.layout_job(job);
    let x = match style.text_align {
        TextAlign::Left => rect.min.x,
        TextAlign::Center => rect.center().x,
        TextAlign::Right => rect.max.x,
    };
    painter
        .with_clip_rect(painter.clip_rect().intersect(rect))
        .galley(egui::pos2(x, rect.min.y), galley, color);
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
                    v.text_editor.show(&ctx, s);
                    egui::CentralPanel::no_frame()
                        .show(ui, |ui| v.show(ui, s, &Toolbar { active: Tool::Text }));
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
}
