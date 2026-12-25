use super::*;
use lineto_doc::FontWeight;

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
    s.mark_saved();
    let initial_version = s.doc_version();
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
        vec![
            egui::Event::Ime(egui::ImeEvent::Commit("中".into())),
            enter.clone(),
        ],
        egui::Modifiers::CTRL,
    );
    assert!(editor.is_open());
    assert_eq!(s.doc_version(), initial_version);
    assert!(!s.has_unsaved_changes());
    assert!(editor.draft.as_ref().is_some_and(|d| d.text.contains('中')));
    run(&mut editor, &mut s, vec![enter], egui::Modifiers::CTRL);
    assert!(!editor.is_open());
    assert_eq!(s.doc().elements().len(), 1);
    assert!(
        matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(lineto_doc::ElementKind::Shape{text,..}) if text.contains('中') && !text.contains("wrong target") && !text.ends_with('\n'))
    );
    assert!(s.has_unsaved_changes());
    s.undo();
    assert_eq!(s.doc_version(), initial_version);
    assert!(!s.has_unsaved_changes());
}
#[test]
fn viewport_dpi_keeps_inline_caret_aligned_with_finished_text() -> Result<(), String> {
    use egui::text::{CCursor, CCursorRange};
    use egui::text_edit::TextEditState;

    let text = "中文 English\n第二行 ABC";
    let runs = vec![TextRun {
        start: 3,
        end: 10,
        style: TextStyle {
            font_weight: Some(FontWeight::Bold),
            ..Default::default()
        },
    }];
    let bounds = Rect::new(100.0, 70.0, 260.0, 138.0);
    for dpi in [1.0, 1.5] {
        for zoom in [0.8, 1.25] {
            for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                let ctx = egui::Context::default();
                crate::fonts::install(&ctx)?;
                let raw = || egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 480.0),
                    )),
                    viewports: [(
                        egui::ViewportId::ROOT,
                        egui::ViewportInfo {
                            native_pixels_per_point: Some(dpi),
                            ..Default::default()
                        },
                    )]
                    .into_iter()
                    .collect(),
                    ..Default::default()
                };
                let outer = egui::Rect::from_min_size(
                    egui::pos2(40.0, 50.0),
                    egui::vec2(160.0, 68.0) * zoom,
                );
                let style = Style {
                    font_size: 18.0,
                    text_align: align,
                    ..Default::default()
                };
                let painted = |out: &egui::FullOutput| {
                    out.shapes.iter().find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(shape) if shape.galley.text() == text => {
                            Some((shape.pos, shape.galley.clone()))
                        }
                        _ => None,
                    })
                };
                let finished = ctx.run_ui(raw(), |ui| {
                    assert_eq!(ui.pixels_per_point(), dpi);
                    crate::fonts::CanvasText::paint_runs(
                        ui.painter(),
                        outer,
                        text,
                        &runs,
                        &style,
                        zoom,
                    );
                });
                let (finished_pos, finished_galley) =
                    painted(&finished).ok_or("missing finished text")?;
                finished.drop_without_applying_deltas();
                let mut session = Session::new();
                let mut editor = TextEditor::default();
                editor.begin_with_runs(None, bounds, text.into(), runs.clone(), style);
                let mut frame = |editor: &mut TextEditor| {
                    ctx.run_ui(raw(), |_| editor.show_at(&ctx, &mut session, outer, zoom))
                };
                for _ in 0..3 {
                    frame(&mut editor).drop_without_applying_deltas();
                }
                let id = egui::Id::new("document_text_draft");
                for (start, end) in [(0, 0), (2, 4), (4, 9), (0, text.chars().count())] {
                    let caret = CCursor::new(end);
                    let mut state = TextEditState::load(&ctx, id).ok_or("missing editor state")?;
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::two(CCursor::new(start), caret)));
                    state.store(&ctx, id);
                    let editing = frame(&mut editor);
                    let (edit_pos, edit_galley) = painted(&editing).ok_or("missing inline text")?;
                    let ime = editing
                        .platform_output
                        .ime
                        .ok_or("missing IME cursor output")?;
                    editing.drop_without_applying_deltas();
                    // Positions are logical points. egui pads the IME rect by 1.5 pt per edge.
                    let edit_caret = edit_pos + edit_galley.pos_from_cursor(caret).min.to_vec2();
                    let finished_caret =
                        finished_pos + finished_galley.pos_from_cursor(caret).min.to_vec2();
                    let ime_caret = ime.cursor_rect.min + egui::vec2(1.5, 1.5);
                    assert!(
                        (edit_caret - finished_caret).length() <= 2.0 / dpi,
                        "{dpi}× / zoom {zoom} / {align:?} / {end}: {edit_caret:?} vs {finished_caret:?}"
                    );
                    assert!(
                        (edit_caret - ime_caret).length() < 0.01,
                        "{edit_caret:?} vs IME {ime_caret:?}"
                    );
                    assert_eq!(
                        editor.draft.as_ref().and_then(|d| d.selection.clone()),
                        (start < end).then_some(start..end)
                    );
                }
                assert!(session.doc().is_empty());
            }
        }
    }
    Ok(())
}
