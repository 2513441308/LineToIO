//! 原位多行文字草稿，空白点击或快捷键提交，编辑期间不修改文档。
use lineto_doc::{ElementId, Style, TextAlign, TextRun, TextStyle};
use lineto_engine::{Command, Session};
use lineto_geom::Rect;
use lineto_log::{next_op, with_op};

#[cfg(all(test, feature = "independent-text"))]
#[path = "text_editor_independent.rs"]
mod independent;

#[derive(Debug)]
struct Draft {
    target: Option<ElementId>,
    bounds: Rect,
    text: String,
    text_runs: Vec<TextRun>,
    style: Style,
    focus: bool,
    composing: bool,
    selection: Option<std::ops::Range<usize>>,
    initial_font_size: Option<(f32, f32)>,
}
#[derive(Debug, Default)]
pub(crate) struct TextEditor {
    draft: Option<Draft>,
    action: TextAction,
    /// 本编辑手势的操作编号，跨帧保留。
    op: Option<u64>,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) enum TextAction {
    #[default]
    None,
    Accept,
    #[cfg(test)]
    Cancel,
}

impl TextEditor {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }
    pub fn begin(&mut self, target: Option<ElementId>, bounds: Rect, text: String, style: Style) {
        self.begin_with_runs(target, bounds, text, Vec::new(), style);
    }
    pub fn begin_with_runs(
        &mut self,
        target: Option<ElementId>,
        bounds: Rect,
        text: String,
        text_runs: Vec<TextRun>,
        style: Style,
    ) {
        if self.draft.is_none() {
            let op = next_op();
            self.op = Some(op);
            tracing::event!(
                target: "ui",
                tracing::Level::INFO,
                event = "text.edit.begin",
                op = op,
                kind = if target.is_some() { "existing" } else { "new" }
            );
            self.draft = Some(Draft {
                target,
                bounds,
                text,
                text_runs,
                style,
                focus: true,
                composing: false,
                selection: None,
                initial_font_size: None,
            });
        }
    }
    pub fn fit_initial_font_size(&mut self) {
        let Some(draft) = &mut self.draft else { return };
        let padding = f64::from(crate::fonts::TEXT_PADDING) * 2.0;
        let [width, height] = lineto_io::settings::TextPreset::default().size;
        // 按默认文字框的可用宽高折算，较紧的方向决定能留出多少排字空间。
        let width_scale = (draft.bounds.width() - padding) / (width - padding);
        let height_scale = (draft.bounds.height() - padding) / (height - padding);
        let reference = draft.style.font_size;
        let range = lineto_io::settings::FONT_RANGE;
        let fit = (f64::from(reference) * width_scale.min(height_scale)).round() as f32;
        let fit = fit.clamp(*range.start(), *range.end());
        draft.initial_font_size = Some((reference, fit));
        draft.style.font_size = fit;
    }
    pub fn apply_style_to_selection(&mut self, style: TextStyle) -> bool {
        let Some(draft) = &mut self.draft else {
            return false;
        };
        let Some(selection) = draft.selection.clone() else {
            return false;
        };
        let start = selection.start;
        let end = selection.end;
        if start >= end {
            return false;
        }
        if start >= draft.text.chars().count() {
            return false;
        }
        let end = end.min(draft.text.chars().count());
        let mut next = Vec::with_capacity(draft.text_runs.len() + 1);
        for run in &draft.text_runs {
            if run.end <= start || run.start >= end {
                next.push(run.clone());
                continue;
            }
            if run.start < start {
                next.push(TextRun {
                    start: run.start,
                    end: start,
                    style: run.style.clone(),
                });
            }
            next.push(TextRun {
                start: run.start.max(start),
                end: run.end.min(end),
                style: TextStyle {
                    font_family: style
                        .font_family
                        .as_ref()
                        .or(run.style.font_family.as_ref())
                        .cloned(),
                    font_size: style.font_size.or(run.style.font_size),
                    font_weight: style.font_weight.or(run.style.font_weight),
                },
            });
            if run.end > end {
                next.push(TextRun {
                    start: end,
                    end: run.end,
                    style: run.style.clone(),
                });
            }
        }
        if !draft
            .text_runs
            .iter()
            .any(|run| run.start < end && run.end > start)
        {
            next.push(TextRun { start, end, style });
        }
        next.sort_by_key(|run| run.start);
        next.retain(|run| run.start < run.end && !run.style.is_empty());
        let mut merged: Vec<TextRun> = Vec::with_capacity(next.len());
        for run in next {
            if let Some(last) = merged.last_mut()
                && last.end == run.start
                && last.style == run.style
            {
                last.end = run.end;
            } else {
                merged.push(run);
            }
        }
        draft.text_runs = merged;
        true
    }
    pub fn selection_style(&self) -> Option<TextStyle> {
        let draft = self.draft.as_ref()?;
        let selection = draft.selection.as_ref()?;
        if selection.start >= selection.end {
            return None;
        }
        let run = draft
            .text_runs
            .iter()
            .find(|run| run.start <= selection.start && run.end >= selection.end)
            .map(|run| run.style.clone())
            .unwrap_or_default();
        Some(run)
    }
    #[cfg(test)]
    fn text_runs_for_test(&self) -> &[TextRun] {
        self.draft
            .as_ref()
            .map_or(&[], |draft| draft.text_runs.as_slice())
    }
    #[cfg(test)]
    pub(crate) fn set_selection_for_test(&mut self, range: std::ops::Range<usize>) {
        if let Some(draft) = &mut self.draft {
            draft.selection = Some(range);
        }
    }
    fn cancel(&mut self) {
        if self.draft.take().is_some() {
            let op = self.op.take();
            if let Some(op) = op {
                tracing::event!(
                    target: "ui",
                    tracing::Level::INFO,
                    event = "text.edit.finished",
                    op = op,
                    result = "cancelled",
                    reason = "escape"
                );
            }
        }
    }
    fn confirm(&mut self, session: &mut Session) {
        if let Some(mut d) = self.draft.take() {
            // 打开空形状直接完成时，临时计算的字号不能单独写入历史。
            if d.text.is_empty()
                && let Some((reference, fit)) = d.initial_font_size
                && d.style.font_size == fit
            {
                d.style.font_size = reference;
            }
            let op = self.op.take().unwrap_or_else(next_op);
            let before = session.doc_version();
            let kind = if d.target.is_some() {
                "existing"
            } else {
                "new"
            };
            with_op(op, || {
                if let Some(id) = d.target {
                    session.execute(Command::EditText {
                        id,
                        text: d.text,
                        text_runs: d.text_runs,
                        style: d.style,
                    });
                } else {
                    session.execute(Command::AddText {
                        bounds: d.bounds,
                        text: d.text,
                        text_runs: d.text_runs,
                        style: d.style,
                    });
                }
            });
            let changed = session.doc_version() != before;
            if changed {
                tracing::event!(
                    target: "ui",
                    tracing::Level::INFO,
                    event = "text.edit.finished",
                    op = op,
                    kind = kind,
                    result = "committed"
                );
            } else {
                tracing::event!(
                    target: "ui",
                    tracing::Level::INFO,
                    event = "text.edit.finished",
                    op = op,
                    kind = kind,
                    result = "no_change",
                    reason = "unchanged"
                );
            }
        }
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.draft.as_ref().map(|d| d.bounds)
    }
    pub fn paint_suspended(&self, painter: &egui::Painter, bounds: egui::Rect, zoom: f32) {
        if let Some(d) = &self.draft {
            paint_runs(painter, bounds, &d.text, &d.text_runs, &d.style, zoom);
        }
    }
    pub fn font_styles(
        &self,
    ) -> impl Iterator<Item = (&lineto_doc::FontFamily, lineto_doc::FontWeight)> {
        self.draft.iter().flat_map(|draft| {
            let style = &draft.style;
            std::iter::once((&style.font_family, style.font_weight)).chain(
                draft.text_runs.iter().map(|run| {
                    (
                        run.style.font_family.as_ref().unwrap_or(&style.font_family),
                        run.style.font_weight.unwrap_or(style.font_weight),
                    )
                }),
            )
        })
    }

    pub fn properties_mut(&mut self) -> Option<(Option<ElementId>, &mut Style)> {
        self.draft.as_mut().map(|d| (d.target, &mut d.style))
    }
    pub fn preview(&self) -> Option<(ElementId, Style)> {
        self.draft
            .as_ref()
            .and_then(|d| d.target.map(|id| (id, d.style.clone())))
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
        self.show_at_impl(
            ctx,
            session,
            outer,
            zoom,
            #[cfg(all(test, feature = "independent-text"))]
            None,
        );
    }

    fn show_at_impl(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        outer: egui::Rect,
        zoom: f32,
        #[cfg(all(test, feature = "independent-text"))] backend: Option<&independent::Backend>,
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
                !composing_this_frame && i.key_pressed(egui::Key::Escape),
            )
        });
        #[cfg(test)]
        let cancel = cancel || matches!(self.action, TextAction::Cancel);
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
        let content = outer.shrink(crate::fonts::TEXT_PADDING * zoom);
        let style = &d.style;
        let vertical = crate::fonts::vertical_align(style);
        let anchor = egui::Align2([egui::Align::Min, vertical]);
        egui::Area::new(egui::Id::new("inline_text_area"))
            .order(egui::Order::Foreground)
            .pivot(anchor)
            .fixed_pos(anchor.pos_in_rect(&content))
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, width: f32| {
                    crate::fonts::CanvasText::layout_runs(
                        ui.painter(),
                        text.as_str(),
                        &d.text_runs,
                        style,
                        zoom,
                        width,
                    )
                };
                #[cfg(all(test, feature = "independent-text"))]
                let clip = ui.clip_rect();
                // Native TextEdit still owns keyboard, local undo and composition. The explicit
                // preview takes drawing and pointer hit testing only when not composing.
                #[cfg(all(test, feature = "independent-text"))]
                let preview = backend.filter(|_| !composing_this_frame).and_then(|b| {
                    b.prepare(content, &d.text, &d.text_runs, style, zoom)
                        .ok()
                        .map(|layout| (b, layout))
                });
                #[cfg(all(test, feature = "independent-text"))]
                if preview.is_some() {
                    ui.set_clip_rect(egui::Rect::NOTHING);
                }
                let out = egui::TextEdit::multiline(&mut d.text)
                    .id(egui::Id::new("document_text_draft"))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .font(crate::fonts::font_id(ctx, style, zoom))
                    .text_color(text_color(style))
                    .desired_width(content.width())
                    .desired_rows(1)
                    .min_size(content.size())
                    .horizontal_align(horizontal(style))
                    .vertical_align(vertical)
                    .layouter(&mut layouter)
                    .show(ui);
                #[cfg(all(test, feature = "independent-text"))]
                if let Some((backend, before)) = preview {
                    ui.set_clip_rect(clip);
                    let after = if out.response.changed() {
                        backend
                            .prepare(content, &d.text, &d.text_runs, style, zoom)
                            .ok()
                    } else {
                        None
                    };
                    if d.focus {
                        out.response.request_focus();
                        d.focus = false;
                    }
                    d.selection =
                        backend.show_edit(ui, &out, after.as_ref().unwrap_or(&before), style);
                    return;
                }
                // TextEdit 只负责正文基础字形；粗体沿用画布同一套偏移叠画，
                // 常规字重不追加任何绘制，避免编辑态出现重复叠字。
                // egui 正文用 `galley_pos - galley.rect.left()` 作为 TextShape 原点；
                // 居中/右对齐时 galley.rect.left() 为负，叠画必须使用同一原点，
                // 否则偏左半个/整个文本宽度，与正文错位重叠。
                let galley_origin = out.galley_pos - egui::vec2(out.galley.rect.left(), 0.0);
                crate::fonts::CanvasText::paint_bold_runs(
                    ui.painter(),
                    galley_origin,
                    &out.galley,
                    &d.text,
                    &d.text_runs,
                    style,
                    zoom,
                    out.galley.job.wrap.max_width,
                );
                if let Some(range) = out.cursor_range {
                    let selected = range.as_sorted_char_range();
                    let start: usize = selected.start.into();
                    let end: usize = selected.end.into();
                    d.selection = (start < end).then_some(start..end);
                }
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

#[cfg(test)]
pub(super) fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    style: &Style,
    zoom: f32,
) {
    crate::fonts::CanvasText::paint_runs(painter, rect, text, &[], style, zoom);
}

pub(super) fn paint_runs(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    runs: &[TextRun],
    style: &Style,
    zoom: f32,
) {
    crate::fonts::CanvasText::paint_runs(painter, rect, text, runs, style, zoom);
}

fn horizontal(style: &Style) -> egui::Align {
    match style.text_align {
        TextAlign::Left => egui::Align::LEFT,
        TextAlign::Center => egui::Align::Center,
        TextAlign::Right => egui::Align::RIGHT,
    }
}
fn text_color(style: &Style) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        style.text_color[0],
        style.text_color[1],
        style.text_color[2],
        style.text_color[3],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::FontWeight;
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
                    egui::CentralPanel::no_frame().show(ui, |ui| {
                        v.show(
                            ui,
                            s,
                            &mut Toolbar {
                                active: Tool::Text,
                                ..Default::default()
                            },
                        )
                    });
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
            matches!(s.doc().elements().iter().next().map(|e|&e.kind),Some(lineto_doc::ElementKind::Text{bounds,text,..}) if *bounds==Rect::new(350.0,240.0,510.0,320.0) && text=="中文 T V 空格")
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
                    &Style {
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
                    paint(ui.painter(), rect, text, &Style::default(), zoom)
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
    fn blank_caret_matches_first_line_at_screenshot_zoom() -> Result<(), String> {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx)?;
        let mut editor = TextEditor::default();
        let mut session = Session::new();
        let outer = egui::Rect::from_min_max(egui::pos2(446.0, 346.0), egui::pos2(860.0, 626.0));
        let style = Style {
            font_size: 96.0,
            text_align: TextAlign::Center,
            vertical_align: lineto_doc::VerticalAlign::Center,
            ..Default::default()
        };
        editor.begin(None, Rect::default(), String::new(), style);
        let mut frame = |events| {
            let out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |_| editor.show_at(&ctx, &mut session, outer, 0.32),
            );
            let caret = out.platform_output.ime.as_ref().map(|ime| ime.cursor_rect);
            out.drop_without_applying_deltas();
            caret
        };
        frame(vec![]);
        frame(vec![]);
        let blank = frame(vec![]).ok_or("空白编辑框没有光标")?;
        let typed = frame(vec![egui::Event::Text("啊啊".into())]).ok_or("输入文字后没有光标")?;
        assert!(
            (blank.center().x - outer.center().x).abs() < 1.0,
            "{blank:?}"
        );
        assert!(
            (blank.center().y - typed.center().y).abs() < 1.0,
            "{blank:?} vs {typed:?}"
        );
        assert!(
            (blank.height() - typed.height()).abs() < 1.0,
            "{blank:?} vs {typed:?}"
        );
        assert!(
            typed.center().x > blank.center().x,
            "{blank:?} vs {typed:?}"
        );
        Ok(())
    }

    #[test]
    fn editing_and_final_layout_match_at_multiple_zoom_and_alignment_values() {
        for zoom in [0.5, 1.0, 2.0] {
            for vertical_align in [
                lineto_doc::VerticalAlign::Top,
                lineto_doc::VerticalAlign::Center,
                lineto_doc::VerticalAlign::Bottom,
            ] {
                for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                    let ctx = egui::Context::default();
                    let mut editor = TextEditor::default();
                    let mut session = Session::new();
                    let outer = egui::Rect::from_min_size(
                        egui::pos2(260.0, 150.0),
                        egui::vec2(240.0 * zoom, 160.0 * zoom),
                    );
                    let style = Style {
                        vertical_align,
                        text_align: align,
                        font_size: 20.0,
                        ..Default::default()
                    };
                    let text = "First line\nSecond line";
                    editor.begin(None, Rect::default(), text.into(), style.clone());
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
                        paint(ui.painter(), outer, text, &style, zoom)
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
                        "编辑/显示文字坐标不一致: {align:?} {vertical_align:?} zoom {zoom}: {actual:?} vs {expected:?}"
                    );
                }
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
    #[test]
    fn selected_text_style_only_changes_selected_characters() {
        let mut editor = TextEditor::default();
        editor.begin_with_runs(
            None,
            Rect::new(0.0, 0.0, 200.0, 80.0),
            "我的文字".into(),
            Vec::new(),
            Style::default(),
        );
        editor.set_selection_for_test(2..4);
        assert!(editor.apply_style_to_selection(TextStyle {
            font_size: Some(36.0),
            font_weight: Some(FontWeight::Bold),
            ..Default::default()
        }));
        let runs = editor.text_runs_for_test();
        assert_eq!(runs.len(), 1);
        assert_eq!((runs[0].start, runs[0].end), (2, 4));
        assert_eq!(runs[0].style.font_size, Some(36.0));
        assert_eq!(runs[0].style.font_weight, Some(FontWeight::Bold));
    }
    #[test]
    fn inline_editor_bold_paint_adds_visible_overlay_compared_to_regular() {
        let ctx = egui::Context::default();
        let outer = egui::Rect::from_min_size(egui::pos2(260.0, 150.0), egui::vec2(240.0, 160.0));
        let mut regular = TextEditor::default();
        regular.begin(None, Rect::default(), "粗体测试".into(), Style::default());
        let mut out_regular = ctx.run_ui(egui::RawInput::default(), |_| {
            regular.show_at(&ctx, &mut Session::new(), outer, 1.0);
        });
        out_regular.textures_delta.clear();
        let regular_texts = out_regular
            .shapes
            .iter()
            .filter(|c| matches!(&c.shape, egui::Shape::Text(_)))
            .count();
        out_regular.drop_without_applying_deltas();

        let mut bold = TextEditor::default();
        bold.begin(
            None,
            Rect::default(),
            "粗体测试".into(),
            Style {
                font_weight: FontWeight::Bold,
                ..Style::default()
            },
        );
        let mut out_bold = ctx.run_ui(egui::RawInput::default(), |_| {
            bold.show_at(&ctx, &mut Session::new(), outer, 1.0);
        });
        out_bold.textures_delta.clear();
        let bold_texts = out_bold
            .shapes
            .iter()
            .filter(|c| matches!(&c.shape, egui::Shape::Text(_)))
            .count();
        out_bold.drop_without_applying_deltas();
        assert!(
            bold_texts > regular_texts,
            "编辑态粗体应增加可见叠画：常规 {regular_texts}，粗体 {bold_texts}"
        );
    }
    #[test]
    fn overflowing_inline_text_is_centered_and_not_clipped_to_shape() {
        let ctx = egui::Context::default();
        let mut editor = TextEditor::default();
        let mut session = Session::new();
        let outer = egui::Rect::from_min_size(egui::pos2(260.0, 150.0), egui::vec2(240.0, 80.0));
        let style = Style {
            font_size: 36.0,
            ..Default::default()
        };
        let text = "第一行\n第二行\n第三行";
        editor.begin(None, Rect::default(), text.into(), style.clone());
        for _ in 0..2 {
            ctx.run_ui(egui::RawInput::default(), |_| {
                editor.show_at(&ctx, &mut session, outer, 1.0)
            })
            .drop_without_applying_deltas();
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
            editor.show_at(&ctx, &mut session, outer, 1.0)
        });
        out.textures_delta.clear();
        let found = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == text => {
                Some((t.pos, t.galley.rect, t.galley.size(), c.clip_rect))
            }
            _ => None,
        });
        assert!(found.is_some(), "未找到编辑文字绘制");
        let Some((pos, galley_rect, size, clip_rect)) = found else {
            out.drop_without_applying_deltas();
            return;
        };
        let content = outer.shrink(8.0);
        assert!(
            size.y > content.height(),
            "用例应高于形状内容区: size={size:?} content={content:?}"
        );
        let center = pos + galley_rect.center().to_vec2();
        assert!(
            (center - content.center()).length() < 1.0,
            "溢出编辑文字应围绕形状中心: {center:?} vs {:?}",
            content.center()
        );
        assert!(
            clip_rect.height() >= size.y,
            "编辑文字不应被裁到形状内容区: clip={clip_rect:?} size={size:?}"
        );
        out.drop_without_applying_deltas();
    }
}
