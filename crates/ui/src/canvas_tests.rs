use super::*;

fn add_shape(session: &mut Session, kind: ShapeKind, x: f64) -> ElementId {
    session.execute(Command::AddShape {
        kind,
        bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
        style: Style::default(),
    });
    session.selection().ids()[0]
}

fn shape_x(session: &Session, id: ElementId) -> f64 {
    session
        .doc()
        .elements()
        .get(id)
        .map_or(f64::NAN, |e| e.bounds().min_x)
}

fn raw_input(events: Vec<egui::Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(ERect::from_min_size(Pos2::ZERO, egui::vec2(1000.0, 700.0))),
        events,
        ..Default::default()
    }
}

fn button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn frame(
    ctx: &egui::Context,
    view: &mut CanvasView,
    session: &mut Session,
    tool: Tool,
    events: Vec<egui::Event>,
) {
    ctx.run_ui(raw_input(events), |ui| {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            view.show(
                ui,
                session,
                &mut Toolbar {
                    active: tool,
                    ..Default::default()
                },
            )
        });
    })
    .drop_without_applying_deltas();
}

#[test]
fn switching_zoom_controls_during_animation_preserves_visible_center() {
    for action in [0, 1, 2] {
        let mut view = CanvasView::new();
        view.viewport_size = (1000.0, 700.0);
        view.set_zoom_target_at(900.0, 200.0, 2.0);
        view.tick_zoom(1.0 / 60.0);
        let before = view.to_doc(500.0, 350.0);
        match action {
            0 => view.nudge_zoom(1.25),
            1 => view.nudge_zoom(0.8),
            _ => view.reset_zoom(),
        }
        for _ in 0..90 {
            view.tick_zoom(1.0 / 60.0);
            let after = view.to_doc(500.0, 350.0);
            assert!((before.0 - after.0).abs() < 1e-8);
            assert!((before.1 - after.1).abs() < 1e-8);
        }
    }
}

#[test]
fn wheel_pan_and_zoom_limits_preserve_their_anchor() {
    let mut view = CanvasView::new();
    view.set_zoom_target_at(730.0, 220.0, 2.0);
    let before = view.to_doc(730.0, 220.0);
    view.tick_zoom(0.02);
    view.pan(egui::vec2(20.0, 10.0));
    let after_pan = view.to_doc(730.0, 220.0);
    for _ in 0..90 {
        view.tick_zoom(0.02);
    }
    let after = view.to_doc(730.0, 220.0);
    assert!((after_pan.0 - after.0).abs() < 1e-8);
    assert!((after_pan.1 - after.1).abs() < 1e-8);
    assert!(after.0 < before.0);
    for factor in [1e9, 1e-9] {
        let anchor = view.to_doc(730.0, 220.0);
        view.set_zoom_target_at(730.0, 220.0, factor);
        for _ in 0..90 {
            view.tick_zoom(0.02);
        }
        let after = view.to_doc(730.0, 220.0);
        assert!((anchor.0 - after.0).abs() < 1e-8);
        assert!((anchor.1 - after.1).abs() < 1e-8);
        assert!((MIN_ZOOM..=MAX_ZOOM).contains(&view.zoom));
    }
}

#[test]
fn ellipse_paint_uses_both_radii_and_meets_connector() {
    for zoom in [0.5, 1.0, 2.0] {
        let ctx = egui::Context::default();
        let mut session = Session::new();
        let a = add_shape(&mut session, ShapeKind::Ellipse, 100.0);
        let b = add_shape(&mut session, ShapeKind::Rect, 400.0);
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        let mut view = CanvasView::new();
        view.zoom = zoom;
        let mut output = ctx.run_ui(raw_input(vec![]), |ui| {
            view.draw_elements(ui.painter(), Pos2::ZERO, &session);
        });
        // No GPU in this test: acknowledge texture deltas before assertions can unwind.
        output.textures_delta.clear();
        let ellipses: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Ellipse(shape) => Some(shape),
                _ => None,
            })
            .collect();
        assert_eq!(ellipses.len(), 2, "ellipse fill and stroke must be present");
        for ellipse in ellipses {
            assert_eq!(
                ellipse.radius,
                egui::vec2(70.0 * zoom as f32, 32.0 * zoom as f32)
            );
            assert_eq!(ellipse.center.x + ellipse.radius.x, (240.0 * zoom) as f32);
        }
        output.drop_without_applying_deltas();
    }
}

#[test]
fn canvas_drag_is_one_history_step_and_updates_arrow_display() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 600.0);
    session.execute(Command::Connect {
        from: a,
        to: b,
        style: Style::default(),
    });
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    for i in 0..206 {
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![egui::Event::PointerMoved(egui::pos2(
                180.0 + i as f32,
                132.0,
            ))],
        );
    }
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(egui::pos2(385.0, 132.0), false)],
    );
    let moved_x = shape_x(&session, a);
    assert!(moved_x > 250.0);
    assert_eq!(shape_x(&session, b), 600.0);
    let display = lineto_render::build(session.doc(), &[]);
    assert!(display.items.iter().any(|item| matches!(item,
        DisplayItem::Arrow(arrow) if arrow.start.x == moved_x + 140.0 && arrow.end.x == 600.0)));
    session.undo();
    assert_eq!(shape_x(&session, a), 100.0);
    session.redo();
    assert_eq!(shape_x(&session, a), moved_x);
    // A subsequent ordinary command must not be merged into the released drag.
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 1.0,
        dy: 0.0,
    });
    session.undo();
    assert_eq!(shape_x(&session, a), moved_x);
}

#[test]
fn connect_tool_ignores_arrow_but_select_tool_can_select_it() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 600.0);
    session.execute(Command::Connect {
        from: a,
        to: b,
        style: Style::default(),
    });
    let on_arrow = egui::pos2(400.0, 132.0);
    assert!(
        view.hit_test(&session, on_arrow.x as f64, on_arrow.y as f64)
            .and_then(|id| session.doc().elements().get(id))
            .is_some_and(|e| e.is_arrow())
    );
    frame(&ctx, &mut view, &mut session, Tool::Connect, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(on_arrow), button(on_arrow, true)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(egui::pos2(410.0, 132.0))],
    );
    assert_eq!(view.connecting_from, None);
    let end = egui::pos2(670.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(end), button(end, false)],
    );
    assert_eq!(session.doc().elements().len(), 3);
}

#[test]
fn valid_fast_connection_uses_press_origin_and_follows_move_and_delete() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 600.0);
    frame(&ctx, &mut view, &mut session, Tool::Connect, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(670.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(end)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![button(end, false)],
    );
    assert_eq!(session.doc().elements().len(), 3);
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 10.0,
        dy: 0.0,
    });
    let display = lineto_render::build(session.doc(), &[]);
    assert!(display.items.iter().any(|item| matches!(item,
        DisplayItem::Arrow(arrow) if arrow.start.x == 250.0 && arrow.end.x == 600.0)));
    session.execute(Command::Delete { ids: vec![b] });
    assert_eq!(session.doc().elements().len(), 1);
    assert_eq!(view.connecting_from, None);
}

#[test]
fn drag_interruptions_finish_history_group_without_losing_position() {
    for interruption in [0, 1, 2] {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut session = Session::new();
        let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
        frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
        let start = egui::pos2(170.0, 132.0);
        let end = egui::pos2(210.0, 132.0);
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![egui::Event::PointerMoved(end)],
        );
        let moved_x = shape_x(&session, id);
        assert!(moved_x > 100.0);
        match interruption {
            0 => frame(
                &ctx,
                &mut view,
                &mut session,
                Tool::Select,
                vec![button(end, false), egui::Event::PointerGone],
            ),
            1 => frame(
                &ctx,
                &mut view,
                &mut session,
                Tool::Place(ShapeKind::Rect),
                vec![],
            ),
            _ => frame(
                &ctx,
                &mut view,
                &mut session,
                Tool::Select,
                vec![egui::Event::PointerButton {
                    pos: end,
                    button: egui::PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                }],
            ),
        }
        assert_eq!(view.dragging, None);
        session.execute(Command::Translate {
            ids: vec![id],
            dx: 1.0,
            dy: 0.0,
        });
        session.undo();
        assert_eq!(shape_x(&session, id), moved_x);
        session.undo();
        assert_eq!(shape_x(&session, id), 100.0);
    }
}

#[test]
fn transparent_selected_shape_preserves_its_stroke_and_hit_area() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let view = CanvasView::new();
    assert_eq!(view.hit_test(&session, 170.0, 132.0), Some(id));
    let mut output = ctx.run_ui(raw_input(vec![]), |ui| {
        view.draw_elements(ui.painter(), Pos2::ZERO, &session)
    });
    output.textures_delta.clear();
    let strokes: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.width() == 140.0 => Some(r),
            _ => None,
        })
        .collect();
    assert!(
        strokes
            .iter()
            .any(|r| r.stroke.color == color32(Style::default().stroke))
    );
    assert!(strokes.iter().all(|r| r.fill.a() == 0));
}

#[test]
fn placement_uses_shape_specific_proportions() {
    for (kind, w, h) in [
        (ShapeKind::Rect, 160.0, 100.0),
        (ShapeKind::RoundedRect, 160.0, 100.0),
        (ShapeKind::Diamond, 140.0, 120.0),
        (ShapeKind::Ellipse, 144.0, 104.0),
        (ShapeKind::Terminator, 160.0, 80.0),
    ] {
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        let mut s = Session::new();
        let pos = egui::pos2(400.0, 300.0);
        frame(&ctx, &mut v, &mut s, Tool::Place(kind), vec![]);
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Place(kind),
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Place(kind),
            vec![button(pos, false)],
        );
        let b = s
            .doc()
            .elements()
            .iter()
            .next()
            .map(|e| e.bounds())
            .unwrap_or_default();
        assert_eq!((b.width(), b.height()), (w, h));
    }
}

#[test]
fn resize_gesture_previews_then_commits_once_or_cancels() {
    for zoom in [0.5, 1.0, 2.0] {
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        v.zoom = zoom;
        v.zoom_target = zoom;
        let mut s = Session::new();
        let id = add_shape(&mut s, ShapeKind::Rect, 100.0);
        let old = s
            .doc()
            .elements()
            .get(id)
            .map(|e| e.bounds())
            .unwrap_or_default();
        let start = egui::pos2((240.0 * zoom) as f32, (164.0 * zoom) as f32);
        frame(&ctx, &mut v, &mut s, Tool::Select, vec![]);
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Select,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        for n in 1..=205 {
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Select,
                vec![egui::Event::PointerMoved(
                    start + egui::vec2(n as f32 * zoom as f32, 40.0 * zoom as f32),
                )],
            );
            assert_eq!(s.doc().elements().get(id).map(|e| e.bounds()), Some(old));
        }
        let end = start + egui::vec2(205.0 * zoom as f32, 40.0 * zoom as f32);
        frame(&ctx, &mut v, &mut s, Tool::Select, vec![button(end, false)]);
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.bounds()),
            Some(Rect::new(100.0, 100.0, 445.0, 204.0))
        );
        s.undo();
        assert_eq!(s.doc().elements().get(id).map(|e| e.bounds()), Some(old));
        s.redo();
        s.selection_mut().set(vec![id]);
        let new_start = end;
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Select,
            vec![
                egui::Event::PointerMoved(new_start),
                button(new_start, true),
            ],
        );
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Select,
            vec![egui::Event::PointerMoved(
                new_start + egui::vec2(30.0, 30.0),
            )],
        );
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Select,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        frame(
            &ctx,
            &mut v,
            &mut s,
            Tool::Select,
            vec![button(new_start, false)],
        );
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.bounds()),
            Some(Rect::new(100.0, 100.0, 445.0, 204.0))
        );
    }
}

#[test]
fn all_resize_handles_keep_screen_hit_size_and_interrupt_cleanly() {
    for zoom in [0.5, 1.0, 2.0] {
        for (h, expected) in [
            ((-1, -1), Rect::new(80.0, 90.0, 240.0, 164.0)),
            ((0, -1), Rect::new(100.0, 90.0, 240.0, 164.0)),
            ((1, -1), Rect::new(100.0, 90.0, 220.0, 164.0)),
            ((1, 0), Rect::new(100.0, 100.0, 220.0, 164.0)),
            ((1, 1), Rect::new(100.0, 100.0, 220.0, 154.0)),
            ((0, 1), Rect::new(100.0, 100.0, 240.0, 154.0)),
            ((-1, 1), Rect::new(80.0, 100.0, 240.0, 154.0)),
            ((-1, 0), Rect::new(80.0, 100.0, 240.0, 164.0)),
        ] {
            let ctx = egui::Context::default();
            let mut v = CanvasView::new();
            v.zoom = zoom;
            v.zoom_target = zoom;
            let mut s = Session::new();
            let id = add_shape(&mut s, ShapeKind::Rect, 100.0);
            let b = Rect::new(100.0, 100.0, 240.0, 164.0);
            let p = resize::handle_position(v.screen_rect(Pos2::ZERO, b), h);
            assert!(
                v.resize_hit(&s, Pos2::ZERO, p + egui::vec2(3.0, 3.0))
                    .is_some()
            );
            frame(&ctx, &mut v, &mut s, Tool::Select, vec![]);
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Select,
                vec![egui::Event::PointerMoved(p), button(p, true)],
            );
            let end = p - egui::vec2(20.0 * zoom as f32, 10.0 * zoom as f32);
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Select,
                vec![egui::Event::PointerMoved(end)],
            );
            frame(&ctx, &mut v, &mut s, Tool::Select, vec![button(end, false)]);
            assert_eq!(
                s.doc().elements().get(id).map(|e| e.bounds()),
                Some(expected)
            );
        }
    }
}

#[test]
fn connection_drag_has_full_preview_matching_final_endpoints_and_color() {
    let ctx = egui::Context::default();
    let mut v = CanvasView::new();
    let mut s = Session::new();
    let a = add_shape(&mut s, ShapeKind::Ellipse, 100.0);
    let b = add_shape(&mut s, ShapeKind::Diamond, 400.0);
    v.new_style.stroke = [210, 40, 50, 255];
    frame(&ctx, &mut v, &mut s, Tool::Connect, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(470.0, 132.0);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(end)],
    );
    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            v.show(
                ui,
                &mut s,
                &mut Toolbar {
                    active: Tool::Connect,
                    ..Default::default()
                },
            )
        });
    });
    out.textures_delta.clear();
    let color = color32([210, 40, 50, 255]);
    assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::LineSegment{points,stroke} if *points==[egui::pos2(240.0,132.0),egui::pos2(400.0,132.0)] && stroke.color==color)));
    assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Path(p) if p.fill==color && p.points.first()==Some(&egui::pos2(400.0,132.0)))));
    out.drop_without_applying_deltas();
    assert_eq!(s.doc().elements().len(), 2);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![button(end, false)],
    );
    let display = lineto_render::build(s.doc(), &[]);
    assert!(display.items.iter().any(|i|matches!(i,DisplayItem::Arrow(ar) if ar.start==lineto_geom::Point::new(240.0,132.0) && ar.end==lineto_geom::Point::new(400.0,132.0) && ar.style.stroke==[210,40,50,255])));
    assert!(s.doc().elements().get(a).is_some() && s.doc().elements().get(b).is_some());
    s.undo();
    assert_eq!(s.doc().elements().len(), 2);
}

#[test]
fn vertical_connection_display_hit_and_resize_preview_share_geometry() {
    let ctx = egui::Context::default();
    let mut v = CanvasView::new();
    let mut s = Session::new();
    s.execute(Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: Rect::new(100.0, 100.0, 244.0, 204.0),
        style: Style::default(),
    });
    let a = s.selection().ids()[0];
    s.execute(Command::AddShape {
        kind: ShapeKind::Diamond,
        bounds: Rect::new(102.0, 350.0, 242.0, 470.0),
        style: Style::default(),
    });
    let b = s.selection().ids()[0];
    s.execute(Command::Connect {
        from: a,
        to: b,
        style: Style::default(),
    });
    let arrow = s
        .doc()
        .elements()
        .iter()
        .find(|e| e.is_arrow())
        .map(|e| e.id);
    assert_eq!(v.hit_test(&s, 172.0, 277.0), arrow);
    assert!(v.hit_test(&s, 250.0, 277.0).is_none());
    s.selection_mut().set(vec![a]);
    v.resizing = Some(resize::ResizeDraft {
        id: a,
        original: Rect::new(100.0, 100.0, 244.0, 204.0),
        bounds: Rect::new(100.0, 100.0, 244.0, 300.0),
        handle: (0, 1),
        start: (172.0, 204.0),
    });
    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        v.draw_elements(ui.painter(), Pos2::ZERO, &s)
    });
    out.textures_delta.clear();
    assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::LineSegment{points,..} if *points==[egui::pos2(172.0,300.0),egui::pos2(172.0,350.0)])));
    out.drop_without_applying_deltas();
    assert_eq!(
        s.doc().elements().get(a).map(|e| e.bounds().max_y),
        Some(204.0)
    );
    v.finish_resize(&mut s);
    assert_eq!(v.hit_test(&s, 172.0, 325.0), arrow);
    s.execute(Command::Delete { ids: vec![a] });
    assert!(s.doc().elements().iter().all(|e| !e.is_arrow()));
    s.undo();
    assert_eq!(v.hit_test(&s, 172.0, 325.0), arrow);
}

#[test]
fn escape_connection_drops_preview_and_keeps_redo() {
    let ctx = egui::Context::default();
    let mut v = CanvasView::new();
    let mut s = Session::new();
    let a = add_shape(&mut s, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut s, ShapeKind::Rect, 400.0);
    s.execute(Command::SetText {
        id: a,
        text: "test".into(),
    });
    s.undo();
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(470.0, 132.0);
    frame(&ctx, &mut v, &mut s, Tool::Connect, vec![]);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(end)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![button(end, false)],
    );
    assert!(v.connecting_from.is_none());
    assert_eq!(s.doc().elements().len(), 2);
    assert!(s.history().can_redo());
    assert!(s.doc().elements().get(b).is_some());
}

#[test]
fn drag_creation_previews_in_both_directions_then_selects_eight_handles() {
    for zoom in [0.5, 1.0, 2.0] {
        for kind in [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Terminator,
            ShapeKind::Diamond,
            ShapeKind::Ellipse,
        ] {
            for reverse in [false, true] {
                let ctx = egui::Context::default();
                let mut v = CanvasView::new();
                v.zoom = zoom;
                v.zoom_target = zoom;
                let mut s = Session::new();
                let (a, b) = if reverse {
                    (egui::pos2(360.0, 280.0), egui::pos2(160.0, 160.0))
                } else {
                    (egui::pos2(160.0, 160.0), egui::pos2(360.0, 280.0))
                };
                frame(&ctx, &mut v, &mut s, Tool::Place(kind), vec![]);
                frame(
                    &ctx,
                    &mut v,
                    &mut s,
                    Tool::Place(kind),
                    vec![egui::Event::PointerMoved(a), button(a, true)],
                );
                frame(
                    &ctx,
                    &mut v,
                    &mut s,
                    Tool::Place(kind),
                    vec![egui::Event::PointerMoved(b)],
                );
                assert!(s.doc().is_empty(), "拖动预览不得写文档");
                let mut preview = ctx.run_ui(raw_input(vec![]), |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| {
                        v.show(
                            ui,
                            &mut s,
                            &mut Toolbar {
                                active: Tool::Place(kind),
                                ..Default::default()
                            },
                        )
                    });
                });
                preview.textures_delta.clear();
                let rect = ERect::from_min_max(egui::pos2(160.0, 160.0), egui::pos2(360.0, 280.0));
                assert!(
                    preview.shapes.iter().any(|c| match &c.shape {
                        egui::Shape::Rect(r) => r.rect == rect,
                        egui::Shape::Ellipse(e) =>
                            e.center == rect.center() && e.radius == rect.size() / 2.0,
                        egui::Shape::Path(p) =>
                            p.points.contains(&rect.center_top())
                                && p.points.contains(&rect.right_center()),
                        _ => false,
                    }),
                    "应有 {kind:?} 临时轮廓"
                );
                preview.drop_without_applying_deltas();
                let mut toolbar = Toolbar {
                    active: Tool::Place(kind),
                    ..Default::default()
                };
                ctx.run_ui(raw_input(vec![button(b, false)]), |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| v.show(ui, &mut s, &mut toolbar));
                })
                .drop_without_applying_deltas();
                assert_eq!(
                    toolbar.active,
                    Tool::Select,
                    "释放后真实工具状态必须切到选择"
                );
                let expected = Rect::new(160.0 / zoom, 160.0 / zoom, 360.0 / zoom, 280.0 / zoom);
                assert_eq!(s.doc().elements().bounds(), Some(expected));
                let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| v.show(ui, &mut s, &mut toolbar));
                });
                out.textures_delta.clear();
                let handles=out.shapes.iter().filter(|c|matches!(&c.shape,egui::Shape::Rect(r) if r.rect.size()==egui::Vec2::splat(8.0) && r.stroke.width>0.0)).count();
                assert_eq!(handles, 8, "创建后立即进入选择状态并显示八点");
                out.drop_without_applying_deltas();
                s.undo();
                assert!(s.doc().is_empty());
                s.redo();
                assert_eq!(s.doc().elements().bounds(), Some(expected));
            }
        }
    }
}

#[test]
fn creation_cancellation_focus_tool_change_and_pan_do_not_commit() {
    for interruption in 0..4 {
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        let mut s = Session::new();
        let old = add_shape(&mut s, ShapeKind::Rect, 600.0);
        s.execute(Command::SetText {
            id: old,
            text: "redo must survive".into(),
        });
        s.undo();
        let a = egui::pos2(150.0, 260.0);
        let b = egui::pos2(350.0, 390.0);
        let mut tool = Toolbar {
            active: Tool::Place(ShapeKind::Diamond),
            ..Default::default()
        };
        let run = |v: &mut CanvasView, s: &mut Session, t: &mut Toolbar, input| {
            ctx.run_ui(input, |ui| {
                egui::CentralPanel::no_frame().show(ui, |ui| v.show(ui, s, t));
            })
            .drop_without_applying_deltas();
        };
        run(&mut v, &mut s, &mut tool, raw_input(vec![]));
        run(
            &mut v,
            &mut s,
            &mut tool,
            raw_input(vec![egui::Event::PointerMoved(a), button(a, true)]),
        );
        run(
            &mut v,
            &mut s,
            &mut tool,
            raw_input(vec![egui::Event::PointerMoved(b)]),
        );
        let mut input = raw_input(vec![]);
        match interruption {
            0 => input.events.push(egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }),
            1 => input.focused = false,
            2 => tool.active = Tool::Select,
            _ => input.events.push(egui::Event::Key {
                key: egui::Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }),
        }
        run(&mut v, &mut s, &mut tool, input);
        run(&mut v, &mut s, &mut tool, raw_input(vec![button(b, false)]));
        assert!(v.placement.is_none());
        assert_eq!(s.doc().elements().len(), 1);
        assert!(s.history().can_redo());
        assert_eq!(
            s.doc().elements().get(old).map(|e| e.bounds()),
            Some(Rect::new(600.0, 100.0, 740.0, 164.0))
        );
    }
}

#[test]
fn long_creation_is_one_history_step_and_small_drag_has_minimum_size() {
    for small in [false, true] {
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        let mut s = Session::new();
        let mut tool = Toolbar {
            active: Tool::Place(ShapeKind::Ellipse),
            ..Default::default()
        };
        let run = |v: &mut CanvasView, s: &mut Session, t: &mut Toolbar, events| {
            ctx.run_ui(raw_input(events), |ui| {
                egui::CentralPanel::no_frame().show(ui, |ui| v.show(ui, s, t));
            })
            .drop_without_applying_deltas();
        };
        let a = egui::pos2(250.0, 250.0);
        run(&mut v, &mut s, &mut tool, vec![]);
        run(
            &mut v,
            &mut s,
            &mut tool,
            vec![egui::Event::PointerMoved(a), button(a, true)],
        );
        let n = if small { 1 } else { 205 };
        for i in 1..=n {
            run(
                &mut v,
                &mut s,
                &mut tool,
                vec![egui::Event::PointerMoved(
                    a + egui::vec2(i as f32 * 10.0 / 205.0, 10.0),
                )],
            );
            assert!(s.doc().is_empty());
        }
        run(
            &mut v,
            &mut s,
            &mut tool,
            vec![button(a + egui::vec2(10.0, 10.0), false)],
        );
        assert_eq!(
            s.doc().elements().bounds(),
            Some(Rect::new(250.0, 250.0, 282.0, 282.0))
        );
        assert_eq!(tool.active, Tool::Select);
        s.undo();
        assert!(s.doc().is_empty());
    }
}

#[test]
fn arrow_can_be_drawn_on_empty_canvas_and_moved_as_one_history_step() {
    let ctx = egui::Context::default();
    let mut v = CanvasView::new();
    let mut s = Session::new();
    let a = egui::pos2(300.0, 200.0);
    let b = egui::pos2(550.0, 350.0);
    frame(&ctx, &mut v, &mut s, Tool::Connect, vec![]);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(a), button(a, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Connect,
        vec![egui::Event::PointerMoved(b)],
    );
    assert!(s.doc().is_empty(), "拖动预览不写文档");
    frame(&ctx, &mut v, &mut s, Tool::Connect, vec![button(b, false)]);
    let arrow = s
        .doc()
        .elements()
        .iter()
        .find(|e| e.is_arrow())
        .map(|e| e.id);
    assert!(arrow.is_some(), "空白处必须能独立画箭头");
    let display = lineto_render::build(s.doc(), &[]);
    assert!(display.items.iter().any(|i|matches!(i,DisplayItem::Arrow(a) if a.start==lineto_geom::Point::new(300.0,200.0)&&a.end==lineto_geom::Point::new(550.0,350.0))));
    let mid = egui::pos2(425.0, 275.0);
    let end = mid + egui::vec2(40.0, 20.0);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(mid), button(mid, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(end)],
    );
    frame(&ctx, &mut v, &mut s, Tool::Select, vec![button(end, false)]);
    assert!(lineto_render::build(s.doc(),&[]).items.iter().any(|i|matches!(i,DisplayItem::Arrow(a) if a.start==lineto_geom::Point::new(340.0,220.0)&&a.end==lineto_geom::Point::new(590.0,370.0))));
    s.undo();
    assert_eq!(lineto_render::build(s.doc(), &[]), display);
    s.undo();
    assert!(s.doc().is_empty());
    s.redo();
    assert_eq!(lineto_render::build(s.doc(), &[]), display);
}

#[test]
fn arrow_endpoint_drag_binds_detaches_and_tracks_shape_with_undo() {
    let ctx = egui::Context::default();
    let mut v = CanvasView::new();
    let mut s = Session::new();
    let shape = add_shape(&mut s, ShapeKind::Rect, 100.0);
    let a = egui::pos2(420.0, 132.0);
    let b = egui::pos2(170.0, 132.0);
    let drag = |v: &mut CanvasView, s: &mut Session, tool, a, b| {
        frame(
            &ctx,
            v,
            s,
            tool,
            vec![egui::Event::PointerMoved(a), button(a, true)],
        );
        frame(&ctx, v, s, tool, vec![egui::Event::PointerMoved(b)]);
        frame(&ctx, v, s, tool, vec![button(b, false)]);
    };
    frame(&ctx, &mut v, &mut s, Tool::Connect, vec![]);
    v.new_style = Style {
        stroke: [1, 90, 180, 255],
        stroke_width: 3.0,
        ..Style::default()
    };
    drag(&mut v, &mut s, Tool::Connect, a, b);
    let id = s.selection().ids()[0];
    let visible = |s: &Session| {
        lineto_render::build(s.doc(), &[])
            .items
            .into_iter()
            .find_map(|i| match i {
                DisplayItem::Arrow(a) => Some((a.start, a.end, a.style)),
                _ => None,
            })
    };
    let p = lineto_geom::Point::new;
    assert_eq!(
        visible(&s),
        Some((p(420.0, 132.0), p(240.0, 132.0), v.new_style))
    );
    assert_eq!(v.hit_test(&s, 330.0, 132.0), Some(id));
    assert_eq!(
        s.doc().elements().bounds(),
        Some(Rect::new(100.0, 100.0, 420.0, 164.0))
    );
    let end = egui::pos2(240.0, 132.0);
    let free = egui::pos2(290.0, 240.0);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(end), button(end, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(free)],
    );
    assert!(v.arrow_edit.as_ref().is_some_and(|d| d.valid));
    assert_eq!(
        visible(&s).map(|v| v.1),
        Some(p(240.0, 132.0)),
        "端点预览不写文档"
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![button(free, false)],
    );
    assert_eq!(visible(&s).map(|v| v.1), Some(p(290.0, 240.0)));
    s.undo();
    assert_eq!(visible(&s).map(|v| v.1), Some(p(240.0, 132.0)));
    s.redo();
    assert_eq!(visible(&s).map(|v| v.1), Some(p(290.0, 240.0)));
    s.selection_mut().set(vec![id]);
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(free), button(free, true)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(b)],
    );
    frame(
        &ctx,
        &mut v,
        &mut s,
        Tool::Select,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(&ctx, &mut v, &mut s, Tool::Select, vec![button(b, false)]);
    assert!(v.arrow_edit.is_none());
    assert_eq!(
        visible(&s).map(|v| v.1),
        Some(p(290.0, 240.0)),
        "取消端点草稿不改变正式端点"
    );
    s.selection_mut().set(vec![id]);
    drag(&mut v, &mut s, Tool::Select, free, b);
    s.execute(Command::Translate {
        ids: vec![shape],
        dx: 30.0,
        dy: 0.0,
    });
    assert_eq!(visible(&s).map(|v| v.1), Some(p(270.0, 132.0)));
    assert!(
        matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(ElementKind::Arrow{end:ArrowEndpoint::Bound(target),..}) if *target==shape)
    );
    s.execute(Command::Delete { ids: vec![shape] });
    assert!(s.doc().is_empty());
    s.undo();
    assert_eq!(visible(&s).map(|v| v.1), Some(p(270.0, 132.0)));
}

#[test]
fn arrow_endpoint_snaps_inside_screen_radius_and_stays_free_outside() {
    let mut s = Session::new();
    let shape = add_shape(&mut s, ShapeKind::Rect, 100.0);
    let v = CanvasView::new();
    // 形状右边中点约在 (240, 132)，10 像素内吸附，20 像素外保持自由。
    let inside = v.arrow_endpoint_at(&s, 250.0, 132.0, None);
    assert_eq!(inside, Some(ArrowEndpoint::Bound(shape)));
    let outside = v.arrow_endpoint_at(&s, 262.0, 132.0, None);
    assert!(matches!(outside, Some(ArrowEndpoint::Free(_))));
}

#[test]
fn arrow_line_width_and_head_size_are_visibly_different() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Free(lineto_geom::Point::new(100.0, 100.0)),
        end: ArrowEndpoint::Free(lineto_geom::Point::new(300.0, 100.0)),
        style: Style {
            stroke_width: 3.0,
            arrow_head: lineto_doc::ArrowHead::End,
            ..Style::default()
        },
    });
    let view = CanvasView::new();
    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        view.draw_elements(ui.painter(), Pos2::ZERO, &session);
    });
    out.textures_delta.clear();
    let line_width = out
        .shapes
        .iter()
        .find_map(|c| match &c.shape {
            egui::Shape::LineSegment { stroke, .. } if stroke.width > 2.0 => Some(stroke.width),
            _ => None,
        })
        .unwrap_or(0.0);
    let head = out.shapes.iter().find_map(|c| match &c.shape {
        egui::Shape::Path(p) if p.points.len() == 3 => Some(p.points.clone()),
        _ => None,
    });
    out.drop_without_applying_deltas();
    assert!(line_width >= 2.5, "粗线应实际绘制为粗线：{line_width}");
    assert!(
        head.is_some_and(|points| points[0].distance(points[1]) >= 8.0),
        "箭头头应随线宽放大"
    );
}
