use super::*;

fn add_shape(session: &mut Session, kind: ShapeKind, x: f64) -> ElementId {
    session.execute(Command::AddShape {
        kind,
        bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
        style: Style::default(),
    });
    session.selection().ids()[0]
}

fn point_close_for_test(actual: Point, expected: Point) -> bool {
    (actual.x - expected.x).abs() <= 1e-6 && (actual.y - expected.y).abs() <= 1e-6
}

fn assert_point_close(actual: Point, expected: Point, label: &str) {
    assert!(
        point_close_for_test(actual, expected),
        "{label}: actual={actual:?} expected={expected:?}"
    );
}

fn route_of(session: &Session, id: ElementId) -> Option<Vec<Point>> {
    let (start, end) = arrow_endpoints(session, id);
    session.doc().elements().arrow_route_for(id, start, end)
}

/// 独立测试预期：按源中心到各目标中心的单位方向平均后投影到源轮廓。
fn shared_average_point(source: Rect, kind: ShapeKind, targets: &[Point]) -> Option<Point> {
    let center = source.center();
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    for target in targets {
        let dx = target.x - center.x;
        let dy = target.y - center.y;
        let length = dx.hypot(dy);
        if !length.is_finite() || length <= 1e-9 {
            return None;
        }
        sum_x += dx / length;
        sum_y += dy / length;
    }
    let length = sum_x.hypot(sum_y);
    if !length.is_finite() || length <= 1e-6 {
        return None;
    }
    let point = lineto_doc::boundary_point(
        kind,
        source,
        0.0,
        Point::new(center.x + sum_x / length, center.y + sum_y / length),
    );
    (point.x.is_finite() && point.y.is_finite()).then_some(point)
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

fn frame_output(
    ctx: &egui::Context,
    view: &mut CanvasView,
    session: &mut Session,
    tool: Tool,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(raw_input(events), |ui| {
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
    });
    output.textures_delta.clear();
    output
}

fn frame(
    ctx: &egui::Context,
    view: &mut CanvasView,
    session: &mut Session,
    tool: Tool,
    events: Vec<egui::Event>,
) {
    frame_output(ctx, view, session, tool, events).drop_without_applying_deltas();
}

fn has_selection_border(output: &egui::FullOutput, expected: ERect, accent: egui::Color32) -> bool {
    let expanded = expected.expand(4.0);
    output.shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Rect(rect)
            if rect.rect.min.distance(expanded.min) < 0.01
                && rect.rect.max.distance(expanded.max) < 0.01
                && rect.stroke.width == 1.0
                && rect.stroke.color == accent)
    })
}

fn assert_painted_selection(output: &egui::FullOutput, expected: ERect, accent: egui::Color32) {
    assert!(
        has_selection_border(output, expected, accent),
        "选中框应按预期 bounds 绘制：{expected:?}"
    );
    let centers: Vec<Pos2> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect)
                if rect.rect.size() == egui::Vec2::splat(resize::HANDLE_SIZE)
                    && rect.stroke.width > 0.0 =>
            {
                Some(rect.rect.center())
            }
            _ => None,
        })
        .collect();
    assert_eq!(centers.len(), 8, "应绘制且只绘制 8 个缩放控制点");
    for handle in resize::HANDLES {
        let expected_center = resize::handle_position(expected, handle);
        assert!(
            centers
                .iter()
                .any(|center| center.distance(expected_center) < 0.01),
            "控制点 {handle:?} 应在 {expected_center:?}，实际 {centers:?}"
        );
    }
}

fn drop_output(output: egui::FullOutput) {
    output.drop_without_applying_deltas();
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
fn drag_interruptions_discard_shape_draft_without_changing_document() {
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
        assert!(view.shape_drag.is_some(), "拖动中应存在草稿");
        assert_eq!(shape_x(&session, id), 100.0, "拖动中正式文档不得改变");
        match interruption {
            0 => frame(
                &ctx,
                &mut view,
                &mut session,
                Tool::Select,
                vec![egui::Event::PointerGone],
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
        assert!(view.shape_drag.is_none());
        assert_eq!(view.dragging, None);
        assert_eq!(shape_x(&session, id), 100.0);
        // 释放后也不得补交：一次undo直接撤销最初的AddShape。
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![button(end, false)],
        );
        assert_eq!(shape_x(&session, id), 100.0);
        session.undo();
        assert!(session.doc().is_empty(), "中断取消不应产生History记录");
    }
}

#[test]
fn transparent_selected_shape_preserves_its_stroke_and_hit_area() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let mut view = CanvasView::new();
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
fn interrupted_resize_does_not_reach_a_replacement_document() {
    for interrupt in ["focus", "tool", "document"] {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut session = Session::new();
        let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
        let bounds = shape_bounds(&session, id);
        let start = Pos2::new(240.0, 164.0);
        let end = Pos2::new(280.0, 210.0);
        frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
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
        assert!(view.resizing.is_some(), "{interrupt}: 应已有预览");
        session.mark_saved();
        match interrupt {
            "tool" => frame(
                &ctx,
                &mut view,
                &mut session,
                Tool::Text,
                vec![button(end, false)],
            ),
            "document" => {
                session.load(session.doc().clone());
                frame(
                    &ctx,
                    &mut view,
                    &mut session,
                    Tool::Select,
                    vec![button(end, false)],
                );
            }
            _ => {
                let mut input = raw_input(vec![button(end, false)]);
                input.focused = false;
                ctx.run_ui(input, |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| {
                        view.show(ui, &mut session, &mut Toolbar::default())
                    });
                })
                .drop_without_applying_deltas();
            }
        }
        assert!(view.resizing.is_none(), "{interrupt}");
        assert_eq!(shape_bounds(&session, id), bounds, "{interrupt}");
        assert!(!session.has_unsaved_changes(), "{interrupt}");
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
fn rectangle_to_diamond_returns_to_a_direct_route_when_dragged_below() -> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut s = Session::new();
    let rect = add_shape_bounds(&mut s, Rect::new(359.0, 172.0, 593.0, 364.0));
    s.execute(Command::AddShape {
        kind: ShapeKind::Diamond,
        bounds: Rect::new(650.0, 100.0, 858.0, 338.0),
        style: Style::default(),
    });
    let diamond = s.selection().ids()[0];
    let start = ArrowEndpoint::Bound(rect);
    let end = ArrowEndpoint::Fixed {
        target: diamond,
        direction: Point::new(-0.4, 1.0),
    };
    s.execute(Command::AddArrow {
        start,
        end,
        style: Style::default(),
    });
    let id = s.selection().ids()[0];
    let visible = |s: &Session| {
        lineto_render::build(s.doc(), &[])
            .items
            .into_iter()
            .find_map(|item| {
                if let DisplayItem::Arrow(arrow) = item {
                    Some(arrow.route)
                } else {
                    None
                }
            })
            .ok_or("连接应显示")
    };
    let before = visible(&s)?;
    assert_eq!(before.len(), 2);
    let from = egui::pos2(754.0, 219.0);
    let to = egui::pos2(433.0, 600.0);
    frame(&ctx, &mut view, &mut s, Tool::Select, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    let during = frame_output(
        &ctx,
        &mut view,
        &mut s,
        Tool::Select,
        vec![egui::Event::PointerMoved(to)],
    );
    assert_eq!(visible(&s)?, before, "拖动预览不能提前写入文档");
    frame(
        &ctx,
        &mut view,
        &mut s,
        Tool::Select,
        vec![button(to, false)],
    );
    let after = visible(&s)?;
    assert_eq!(after.len(), 2, "两图之间有空隙，应直接连线：{after:?}");
    assert_eq!(after, [Point::new(433.0, 364.0), Point::new(433.0, 481.0)]);
    assert_eq!(arrow_endpoints(&s, id), (start, end));
    let positions = after
        .iter()
        .map(|p| egui::pos2(p.x as f32, p.y as f32))
        .collect::<Vec<_>>();
    assert!(
        during.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::LineSegment { points, .. } if points.as_slice() == positions.as_slice()
        ) || matches!(&shape.shape, egui::Shape::Path(path) if path.points == positions)),
        "拖动中和松手后应显示同一条直线"
    );
    during.drop_without_applying_deltas();
    s.undo();
    assert_eq!(visible(&s)?, before);
    Ok(())
}

#[test]
fn fixed_diamond_endpoint_routes_outside_after_the_ellipse_moves_across_it()
-> Result<(), &'static str> {
    let view = CanvasView::new();
    let mut s = Session::new();
    let ellipse = add_shape(&mut s, ShapeKind::Ellipse, 100.0);
    s.execute(Command::AddShape {
        kind: ShapeKind::Diamond,
        bounds: Rect::new(400.0, 100.0, 560.0, 260.0),
        style: Style::default(),
    });
    let diamond = s.selection().ids()[0];
    let start = ArrowEndpoint::Fixed {
        target: ellipse,
        direction: Point::new(1.0, 0.2),
    };
    let fixed = ArrowEndpoint::Fixed {
        target: diamond,
        direction: Point::new(-1.0, 0.0),
    };
    s.execute(Command::AddArrow {
        start,
        end: fixed,
        style: Style::default(),
    });
    let id = s.selection().ids()[0];
    assert_eq!(
        s.doc()
            .elements()
            .arrow_route(start, fixed)
            .map(|route| route.len()),
        Some(2),
        "未遮挡时保持直线"
    );
    s.execute(Command::Translate {
        ids: vec![ellipse],
        dx: 540.0,
        dy: 0.0,
    });
    let route = s
        .doc()
        .elements()
        .arrow_route(start, fixed)
        .ok_or("遮挡后应有外侧路线")?;
    assert!(route.len() > 2);
    assert_eq!(
        route.last(),
        Some(&Point::new(400.0, 180.0)),
        "固定端不移动"
    );
    assert_eq!(arrow_endpoints(&s, id), (start, fixed));
    for segment in route.windows(2) {
        for i in 1..100 {
            let t = f64::from(i) / 100.0;
            let p = Point::new(
                segment[0].x * (1.0 - t) + segment[1].x * t,
                segment[0].y * (1.0 - t) + segment[1].y * t,
            );
            assert!(((p.x - 480.0) / 80.0).abs() + ((p.y - 180.0) / 80.0).abs() >= 1.0 - 1e-8);
            assert!(((p.x - 710.0) / 70.0).powi(2) + ((p.y - 132.0) / 32.0).powi(2) >= 1.0 - 1e-8);
        }
    }
    let display = lineto_render::build(s.doc(), &[id]);
    assert!(display.items.iter().any(
        |item| matches!(item, DisplayItem::Arrow(arrow) if arrow.route == route && arrow.selected)
    ));
    let bend = route[1];
    assert_eq!(view.hit_test(&s, bend.x, bend.y), Some(id));
    assert!(display.bounds.is_some_and(|bounds| bounds.contains(bend)));
    // 当直线无法通过时，自动端应朝固定点选择另一侧，不改写端点模型。
    let b = add_shape_bounds(&mut s, Rect::new(500.0, 420.0, 650.0, 540.0));
    let c = add_shape_bounds(&mut s, Rect::new(620.0, 365.0, 900.0, 415.0));
    let fixed = ArrowEndpoint::Fixed {
        target: c,
        direction: Point::new(-1.0, 1.0),
    };
    let auto = ArrowEndpoint::Bound(b);
    let elements = s.doc().elements();
    let (old, _) = elements
        .arrow_points(auto, fixed)
        .ok_or("应能解析原自动端点")?;
    let updated = elements
        .arrow_route(auto, fixed)
        .ok_or("自动端应能调整出路线")?;
    assert_eq!(updated.len(), 2);
    assert_ne!(updated[0], old);
    assert_eq!(updated[1], Point::new(620.0, 415.0));
    Ok(())
}

#[test]
fn shared_start_flips_to_facing_side_when_source_reverses() -> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 240.0, 450.0, 340.0));
    let left = add_shape_bounds(&mut session, Rect::new(180.0, 500.0, 260.0, 580.0));
    let right = add_shape_bounds(&mut session, Rect::new(560.0, 500.0, 640.0, 580.0));
    let original = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(-0.72, 1.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(left),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: original,
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    assert_eq!(arrow_endpoints(&session, first).0, original);
    assert_eq!(arrow_endpoints(&session, second).0, original);
    let targets = [
        shape_bounds(&session, left).center(),
        shape_bounds(&session, right).center(),
    ];
    let initial_expected =
        shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
            .ok_or("初始共享方向应可求")?;
    assert_point_close(
        route_of(&session, first).ok_or("首根箭头应有路线")?[0],
        initial_expected,
        "初始共享起点",
    );
    assert_point_close(
        route_of(&session, second).ok_or("第二根箭头应有路线")?[0],
        initial_expected,
        "初始共享起点应一致",
    );

    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: 400.0,
    });
    let source_bounds = shape_bounds(&session, source);
    let expected = shared_average_point(source_bounds, ShapeKind::Rect, &targets)
        .ok_or("反转后的共享方向应可求")?;
    let static_old = session
        .doc()
        .elements()
        .fixed_endpoint_point(source, Point::new(-0.72, 1.0))
        .ok_or("原固定方向应可解析")?;
    assert!(
        expected.y < static_old.y,
        "反转后共享起点应换到朝向目标的上侧：{expected:?} vs {static_old:?}"
    );
    for id in [first, second] {
        let route = route_of(&session, id).ok_or("反转后仍应有可见路线")?;
        assert_point_close(route[0], expected, "反转后的共享起点");
        assert!(route.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }
    assert_ne!(
        route_of(&session, first).ok_or("首根箭头应有路线")?[0],
        static_old,
        "不能继续停留在创建时的旧固定方向"
    );
    Ok(())
}

#[test]
fn new_arrows_share_a_visible_start_and_move_together_with_source_shape() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 240.0, 450.0, 340.0));
    let right = add_shape_bounds(&mut session, Rect::new(710.0, 240.0, 790.0, 340.0));
    let top = add_shape_bounds(&mut session, Rect::new(360.0, 100.0, 440.0, 160.0));
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    let from = egui::pos2(450.0, 290.0);
    let to = egui::pos2(400.0, 130.0);
    frame(&ctx, &mut view, &mut session, Tool::Connect, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(to)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![button(to, false)],
    );
    let second = session.selection().ids()[0];
    assert_ne!(second, first);
    let shared = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    assert_eq!(
        arrow_endpoints(&session, second),
        (shared, ArrowEndpoint::Bound(top))
    );
    assert_eq!(
        arrow_endpoints(&session, first),
        (shared, ArrowEndpoint::Bound(right))
    );
    let targets = [
        shape_bounds(&session, right).center(),
        shape_bounds(&session, top).center(),
    ];
    let starts = |session: &Session| {
        let elements = session.doc().elements();
        let (first_start, _) = elements
            .arrow_points(
                arrow_endpoints(session, first).0,
                arrow_endpoints(session, first).1,
            )
            .unwrap_or((Point::new(f64::NAN, f64::NAN), Point::ORIGIN));
        let (second_start, _) = elements
            .arrow_points(
                arrow_endpoints(session, second).0,
                arrow_endpoints(session, second).1,
            )
            .unwrap_or((Point::new(f64::NAN, f64::NAN), Point::ORIGIN));
        (first_start, second_start)
    };
    let initial_expected =
        shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
            .unwrap_or(Point::new(f64::NAN, f64::NAN));
    let (first_start, second_start) = starts(&session);
    assert_point_close(first_start, initial_expected, "初始共享起点");
    assert_point_close(second_start, first_start, "两根箭头共享起点");

    // 创建共享箭头应作为一次历史操作；撤销恢复旧箭头未固定起点，重做恢复共同固定。
    session.undo();
    assert!(matches!(
        arrow_endpoints(&session, first).0,
        ArrowEndpoint::Bound(id) if id == source
    ));
    assert!(session.doc().elements().get(second).is_none());
    session.redo();
    assert_eq!(arrow_endpoints(&session, first).0, shared);
    assert_eq!(arrow_endpoints(&session, second).0, shared);

    // 移动共享起点所在形状，两个起点按新几何与目标方向同步重算。
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 60.0,
        dy: 40.0,
    });
    let translated_expected =
        shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
            .unwrap_or(Point::new(f64::NAN, f64::NAN));
    let (first_start, second_start) = starts(&session);
    assert_point_close(first_start, translated_expected, "平移后的共享起点");
    assert_point_close(second_start, first_start, "平移后仍共享");

    // 缩放共享起点所在形状，两个起点投影到同一新轮廓点。
    session.execute(Command::Resize {
        id: source,
        bounds: Rect::new(300.0, 200.0, 500.0, 400.0),
    });
    let resized_expected =
        shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
            .unwrap_or(Point::new(f64::NAN, f64::NAN));
    let (first_start, second_start) = starts(&session);
    assert_point_close(first_start, resized_expected, "缩放后的共享起点");
    assert_point_close(second_start, first_start, "缩放后仍共享");

    // 主动编辑第二根箭头后只改变该箭头，不再与第一根共享起点。
    session.execute(Command::SetArrowEndpoints {
        id: second,
        start: ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(-1.0, 0.0),
        },
        end: ArrowEndpoint::Free(Point::new(200.0, 300.0)),
    });
    assert_eq!(arrow_endpoints(&session, first).0, shared);
    assert_eq!(
        arrow_endpoints(&session, second).0,
        ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(-1.0, 0.0),
        }
    );
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(!session.doc().elements().arrow_start_is_shared(second));

    session.execute(Command::Delete { ids: vec![first] });
    assert_eq!(
        arrow_endpoints(&session, second).0,
        ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(-1.0, 0.0),
        }
    );
}

#[test]
fn shared_start_uses_average_unit_direction_of_group_targets() -> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut session, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(session.doc().elements().arrow_start_is_shared(second));
    let targets = [
        shape_bounds(&session, right).center(),
        shape_bounds(&session, top).center(),
    ];
    let expected = shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
        .ok_or("共享平均方向应可求")?;
    assert_point_close(expected, Point::new(150.0, 0.0), "平均单位方向投影");
    let first_route = route_of(&session, first).ok_or("首根箭头应有路线")?;
    let second_route = route_of(&session, second).ok_or("第二根箭头应有路线")?;
    assert_point_close(first_route[0], expected, "首根共享起点");
    assert_point_close(second_route[0], expected, "第二根共享起点");
    assert_eq!(first_route[0], second_route[0], "同组共享起点必须完全一致");
    Ok(())
}

#[test]
fn shared_start_follows_source_translate_and_resize_and_recomputes_direction()
-> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut session, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    let targets = [
        shape_bounds(&session, right).center(),
        shape_bounds(&session, top).center(),
    ];
    let initial = shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
        .ok_or("初始方向应可求")?;

    session.execute(Command::Translate {
        ids: vec![source],
        dx: 40.0,
        dy: 20.0,
    });
    let translated =
        shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
            .ok_or("平移后方向应可求")?;
    assert!(
        !point_close_for_test(translated, initial),
        "平移后方向应变化"
    );
    for id in [first, second] {
        let route = route_of(&session, id).ok_or("平移后应有路线")?;
        assert_point_close(route[0], translated, "平移后的共享起点");
    }

    session.execute(Command::Resize {
        id: source,
        bounds: Rect::new(40.0, 20.0, 440.0, 320.0),
    });
    let resized = shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
        .ok_or("缩放后方向应可求")?;
    assert!(
        !point_close_for_test(resized, translated),
        "缩放后方向应重算"
    );
    for id in [first, second] {
        let route = route_of(&session, id).ok_or("缩放后应有路线")?;
        assert_point_close(route[0], resized, "缩放后的共享起点");
    }
    Ok(())
}

#[test]
fn shared_start_recomputes_when_any_target_moves() -> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut session, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];

    session.execute(Command::Translate {
        ids: vec![right],
        dx: 0.0,
        dy: 300.0,
    });
    let after_right_move = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, top).center(),
        ],
    )
    .ok_or("移动右侧目标后方向应可求")?;
    assert_point_close(
        after_right_move,
        Point::new(200.0, 0.0),
        "右侧目标下移后的平均方向",
    );
    for id in [first, second] {
        let route = route_of(&session, id).ok_or("目标移动后应有路线")?;
        assert_point_close(route[0], after_right_move, "目标移动后的共享起点");
    }

    session.execute(Command::Translate {
        ids: vec![top],
        dx: 200.0,
        dy: 150.0,
    });
    let after_top_move = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, top).center(),
        ],
    )
    .ok_or("移动上方目标后方向应可求")?;
    assert!(
        !point_close_for_test(after_top_move, after_right_move),
        "另一目标移动后方向也应重算"
    );
    for id in [first, second] {
        let route = route_of(&session, id).ok_or("目标移动后应有路线")?;
        assert_point_close(route[0], after_top_move, "第二目标移动后的共享起点");
    }
    Ok(())
}

#[test]
fn shared_start_splits_after_active_endpoint_drag_and_remaining_group_stays_shared()
-> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(200.0, 250.0, 400.0, 350.0));
    let right = add_shape_bounds(&mut session, Rect::new(650.0, 250.0, 750.0, 350.0));
    let top = add_shape_bounds(&mut session, Rect::new(250.0, 50.0, 350.0, 150.0));
    let bottom = add_shape_bounds(&mut session, Rect::new(250.0, 450.0, 350.0, 550.0));
    let shared = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: shared,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: shared,
        end: ArrowEndpoint::Bound(bottom),
        style: Style::default(),
    });
    let third = session.selection().ids()[0];
    let targets = [
        shape_bounds(&session, right).center(),
        shape_bounds(&session, top).center(),
        shape_bounds(&session, bottom).center(),
    ];
    let initial = shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
        .ok_or("初始方向应可求")?;
    assert_point_close(initial, Point::new(400.0, 300.0), "三箭头共享起点");
    for id in [first, second, third] {
        assert_point_close(
            route_of(&session, id).ok_or("共享箭头应有路线")?[0],
            initial,
            "初始三箭头共享起点",
        );
    }

    let end_handle = *route_of(&session, second)
        .ok_or("选中箭头应有路线")?
        .last()
        .ok_or("箭头应有终点")?;
    let free_target = Point::new(520.0, 280.0);
    let from = egui::pos2(end_handle.x as f32, end_handle.y as f32);
    let to = egui::pos2(free_target.x as f32, free_target.y as f32);
    session.selection_mut().set(vec![second]);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(to)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(to, false)],
    );
    assert!(!session.doc().elements().arrow_start_is_shared(second));
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(session.doc().elements().arrow_start_is_shared(third));
    let (split_start, split_end) = arrow_endpoints(&session, second);
    assert!(matches!(
        split_start,
        ArrowEndpoint::Fixed { target, .. } if target == source
    ));
    assert!(matches!(split_end, ArrowEndpoint::Free(_)));
    let split_route = route_of(&session, second).ok_or("拆分箭头应有路线")?;
    assert_point_close(split_route[0], initial, "拆分箭头保留原可见起点");

    let remaining = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, bottom).center(),
        ],
    )
    .ok_or("剩余共享组方向应可求")?;
    assert_point_close(remaining, Point::new(350.0, 350.0), "剩余组新平均起点");
    assert!(
        !point_close_for_test(remaining, initial),
        "移除拆分箭头后剩余平均方向应变化"
    );
    for id in [first, third] {
        assert_point_close(
            route_of(&session, id).ok_or("剩余箭头应有路线")?[0],
            remaining,
            "剩余共享组保持同一新起点",
        );
    }

    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: 100.0,
    });
    let (split_start, _) = arrow_endpoints(&session, second);
    let ArrowEndpoint::Fixed {
        target, direction, ..
    } = split_start
    else {
        return Err("拆分箭头应保持普通 Fixed 起点");
    };
    let static_expected = session
        .doc()
        .elements()
        .fixed_endpoint_point(target, direction)
        .ok_or("拆分箭头固定方向应可解析")?;
    assert_point_close(
        route_of(&session, second).ok_or("拆分箭头应有路线")?[0],
        static_expected,
        "拆分箭头独立计算固定方向",
    );
    let remaining_after_move = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, bottom).center(),
        ],
    )
    .ok_or("平移后剩余组方向应可求")?;
    assert!(
        !point_close_for_test(remaining_after_move, static_expected),
        "共享组与拆分箭头后续应各自计算"
    );
    for id in [first, third] {
        assert_point_close(
            route_of(&session, id).ok_or("剩余箭头应有路线")?[0],
            remaining_after_move,
            "剩余箭头继续共同计算",
        );
    }
    Ok(())
}

#[test]
fn shared_start_render_preview_split_and_undo_redo_use_same_membership() -> Result<(), &'static str>
{
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut session, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    let targets = [
        shape_bounds(&session, right).center(),
        shape_bounds(&session, top).center(),
    ];
    let initial = shared_average_point(shape_bounds(&session, source), ShapeKind::Rect, &targets)
        .ok_or("初始共享方向应可求")?;
    let displayed_starts = |doc: &lineto_doc::Document| -> Vec<Point> {
        lineto_render::build(doc, &[])
            .items
            .into_iter()
            .filter_map(|item| match item {
                lineto_render::DisplayItem::Arrow(arrow) => Some(arrow.start),
                _ => None,
            })
            .collect()
    };
    let original = displayed_starts(session.doc());
    assert_eq!(original.len(), 2);
    assert_point_close(original[0], initial, "渲染首根共享起点");
    assert_eq!(original[0], original[1]);

    // UI 预览会克隆当前文档；克隆必须保留共享关系，并且修改克隆不能影响正式文档。
    let mut preview = session.doc().clone();
    if let Some(element) = preview.elements_mut().get_mut(source)
        && let ElementKind::Shape { bounds, .. } = &mut element.kind
    {
        *bounds = Rect::new(40.0, 20.0, 240.0, 120.0);
    }
    assert!(preview.elements().arrow_start_is_shared(first));
    assert!(preview.elements().arrow_start_is_shared(second));
    let preview_expected = shared_average_point(
        Rect::new(40.0, 20.0, 240.0, 120.0),
        ShapeKind::Rect,
        &targets,
    )
    .ok_or("预览方向应可求")?;
    assert!(!point_close_for_test(preview_expected, initial));
    let preview_starts = displayed_starts(&preview);
    assert_eq!(preview_starts.len(), 2);
    assert_point_close(preview_starts[0], preview_expected, "预览共享起点");
    assert_point_close(preview_starts[1], preview_expected, "预览共享起点");
    assert_eq!(displayed_starts(session.doc()), original);

    let (stored_start, _) = arrow_endpoints(&session, second);
    session.execute(Command::SetArrowEndpoints {
        id: second,
        start: stored_start,
        end: ArrowEndpoint::Free(Point::new(320.0, 80.0)),
    });
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(!session.doc().elements().arrow_start_is_shared(second));
    let split_display = displayed_starts(session.doc());
    assert_eq!(split_display.len(), 2);
    assert_point_close(
        split_display[0],
        Point::new(200.0, 50.0),
        "剩余箭头渲染起点",
    );
    assert_point_close(split_display[1], initial, "拆分箭头保持原可见起点");

    session.undo();
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(session.doc().elements().arrow_start_is_shared(second));
    let restored = displayed_starts(session.doc());
    assert_point_close(restored[0], initial, "撤销恢复共享渲染起点");
    assert_point_close(restored[1], initial, "撤销恢复共享渲染起点");

    session.redo();
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(!session.doc().elements().arrow_start_is_shared(second));
    let redone = displayed_starts(session.doc());
    assert_point_close(redone[0], Point::new(200.0, 50.0), "重做拆分后剩余箭头渲染");
    assert_point_close(redone[1], initial, "重做拆分后拆分箭头渲染");
    Ok(())
}

#[test]
fn ordinary_fixed_arrows_keep_static_direction_and_are_not_grouped_by_value()
-> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let lower = add_shape_bounds(&mut session, Rect::new(450.0, 300.0, 550.0, 400.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    let mut arrows = Vec::new();
    for end in [ArrowEndpoint::Bound(right), ArrowEndpoint::Bound(lower)] {
        session.execute(Command::AddArrow {
            start: fixed,
            end,
            style: Style::default(),
        });
        arrows.push(session.selection().ids()[0]);
    }
    for &id in &arrows {
        assert!(!session.doc().elements().arrow_start_is_shared(id));
    }
    let static_initial = session
        .doc()
        .elements()
        .fixed_endpoint_point(source, Point::new(1.0, 0.0))
        .ok_or("固定方向应可解析")?;
    assert_point_close(static_initial, Point::new(200.0, 50.0), "普通固定起点");
    session.execute(Command::Translate {
        ids: vec![right],
        dx: 0.0,
        dy: 100.0,
    });
    for &id in &arrows {
        let route = route_of(&session, id).ok_or("普通固定箭头应有路线")?;
        assert_point_close(route[0], static_initial, "目标移动不改变普通 Fixed");
    }
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: 100.0,
    });
    let static_moved = session
        .doc()
        .elements()
        .fixed_endpoint_point(source, Point::new(1.0, 0.0))
        .ok_or("移动后固定方向应可解析")?;
    for &id in &arrows {
        let route = route_of(&session, id).ok_or("普通固定箭头应有路线")?;
        assert_point_close(route[0], static_moved, "普通 Fixed 只随形状几何变化");
    }
    Ok(())
}

#[test]
fn ordinary_fixed_with_same_endpoints_as_shared_arrow_stays_static() -> Result<(), &'static str> {
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut session, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut session, Rect::new(50.0, -200.0, 150.0, -100.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let shared_member = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: shared_member,
        start: fixed,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let shared_other = session.selection().ids()[0];
    session.execute(Command::AddArrow {
        start: fixed,
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let ordinary = session.selection().ids()[0];

    assert_eq!(
        arrow_endpoints(&session, shared_member),
        arrow_endpoints(&session, ordinary),
        "普通 Fixed 箭头必须与共享箭头拥有完全相同的端点"
    );
    let elements = session.doc().elements();
    assert!(elements.arrow_start_is_shared(shared_member));
    assert!(elements.arrow_start_is_shared(shared_other));
    assert!(!elements.arrow_start_is_shared(ordinary));

    let initial_average = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, top).center(),
        ],
    )
    .ok_or("初始共享方向应可求")?;
    let static_start = elements
        .fixed_endpoint_point(source, Point::new(1.0, 0.0))
        .ok_or("普通固定方向应可解析")?;
    assert!(!point_close_for_test(initial_average, static_start));
    assert_point_close(
        route_of(&session, shared_member).ok_or("共享箭头应有路线")?[0],
        initial_average,
        "共享箭头动态起点",
    );
    assert_point_close(
        route_of(&session, shared_other).ok_or("另一共享箭头应有路线")?[0],
        initial_average,
        "共享组动态起点",
    );
    assert_point_close(
        route_of(&session, ordinary).ok_or("普通 Fixed 箭头应有路线")?[0],
        static_start,
        "普通 Fixed 箭头初始静态起点",
    );

    let displayed_starts = |doc: &lineto_doc::Document| -> Vec<Point> {
        lineto_render::build(doc, &[])
            .items
            .into_iter()
            .filter_map(|item| match item {
                lineto_render::DisplayItem::Arrow(arrow) => Some(arrow.start),
                _ => None,
            })
            .collect()
    };
    let initial_display = displayed_starts(session.doc());
    assert_eq!(initial_display.len(), 3);
    assert_point_close(initial_display[0], initial_average, "渲染共享起点");
    assert_point_close(initial_display[1], initial_average, "渲染共享起点");
    assert_point_close(initial_display[2], static_start, "渲染普通 Fixed 起点");

    session.execute(Command::Translate {
        ids: vec![right],
        dx: 0.0,
        dy: 300.0,
    });
    let moved_average = shared_average_point(
        shape_bounds(&session, source),
        ShapeKind::Rect,
        &[
            shape_bounds(&session, right).center(),
            shape_bounds(&session, top).center(),
        ],
    )
    .ok_or("移动共享目标后方向应可求")?;
    assert!(!point_close_for_test(moved_average, initial_average));
    assert_point_close(
        route_of(&session, shared_member).ok_or("移动后共享箭头应有路线")?[0],
        moved_average,
        "移动后共享箭头动态起点",
    );
    assert_point_close(
        route_of(&session, shared_other).ok_or("移动后另一共享箭头应有路线")?[0],
        moved_average,
        "移动后共享组动态起点",
    );
    assert_point_close(
        route_of(&session, ordinary).ok_or("移动后普通 Fixed 箭头应有路线")?[0],
        static_start,
        "移动共享目标后普通 Fixed 起点保持不变",
    );
    let moved_display = displayed_starts(session.doc());
    assert_eq!(moved_display.len(), 3);
    assert_point_close(moved_display[0], moved_average, "移动后渲染共享起点");
    assert_point_close(moved_display[1], moved_average, "移动后渲染共享起点");
    assert_point_close(moved_display[2], static_start, "移动后渲染普通 Fixed 起点");
    Ok(())
}

#[test]
fn shared_start_degenerate_cases_stay_finite_and_valid() -> Result<(), &'static str> {
    // 目标方向完全相反：退回保存的原固定方向。
    let mut opposite = Session::new();
    let source = add_shape_bounds(&mut opposite, Rect::new(0.0, 0.0, 200.0, 100.0));
    let fallback = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(0.0, 1.0),
    };
    opposite.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Free(Point::new(300.0, 50.0)),
        style: Style::default(),
    });
    let first = opposite.selection().ids()[0];
    opposite.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fallback,
        end: ArrowEndpoint::Free(Point::new(-100.0, 50.0)),
        style: Style::default(),
    });
    let second = opposite.selection().ids()[0];
    let fallback_point = opposite
        .doc()
        .elements()
        .fixed_endpoint_point(source, Point::new(0.0, 1.0))
        .ok_or("原固定方向应可解析")?;
    for id in [first, second] {
        let route = route_of(&opposite, id).ok_or("相反目标仍应可解析")?;
        assert_point_close(route[0], fallback_point, "相反方向退回固定方向");
        assert!(route.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        let (start, end) = arrow_endpoints(&opposite, id);
        assert_ne!(start.binding(), end.binding(), "不能形成自连接箭头");
    }

    // 原固定方向本身无效且目标相反：退回首个有效方向。
    let mut invalid_fixed = Session::new();
    let source = add_shape_bounds(&mut invalid_fixed, Rect::new(0.0, 0.0, 200.0, 100.0));
    let zero_direction = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(0.0, 0.0),
    };
    invalid_fixed.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Free(Point::new(300.0, 50.0)),
        style: Style::default(),
    });
    let first = invalid_fixed.selection().ids()[0];
    invalid_fixed.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: zero_direction,
        end: ArrowEndpoint::Free(Point::new(-100.0, 50.0)),
        style: Style::default(),
    });
    let second = invalid_fixed.selection().ids()[0];
    for id in [first, second] {
        let route = route_of(&invalid_fixed, id).ok_or("首个有效方向应可解析")?;
        assert_point_close(route[0], Point::new(200.0, 50.0), "退回首个有效方向");
        assert!(route.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    // 某目标无效：跳过无效目标，其余有效目标仍共同算出有限起点。
    let mut broken = Session::new();
    let source = add_shape_bounds(&mut broken, Rect::new(0.0, 0.0, 200.0, 100.0));
    let right = add_shape_bounds(&mut broken, Rect::new(450.0, 0.0, 550.0, 100.0));
    let top = add_shape_bounds(&mut broken, Rect::new(50.0, -200.0, 150.0, -100.0));
    let shared = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(0.0, 1.0),
    };
    broken.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let first = broken.selection().ids()[0];
    broken.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: shared,
        end: ArrowEndpoint::Bound(top),
        style: Style::default(),
    });
    let second = broken.selection().ids()[0];
    let mut document = broken.doc().clone();
    if let Some(element) = document.elements_mut().get_mut(second)
        && let ElementKind::Arrow { end, .. } = &mut element.kind
    {
        *end = ArrowEndpoint::Bound(ElementId(9999));
    }
    let (first_start, first_end) = arrow_endpoints(&broken, first);
    let (second_start, _) = arrow_endpoints(&broken, second);
    let (start_point, end_point) = document
        .elements()
        .arrow_points(first_start, first_end)
        .ok_or("有效箭头应可解析")?;
    assert_point_close(start_point, Point::new(200.0, 50.0), "跳过无效目标");
    assert!(
        start_point.x.is_finite()
            && start_point.y.is_finite()
            && end_point.x.is_finite()
            && end_point.y.is_finite()
    );
    let dangling_end = ArrowEndpoint::Bound(ElementId(9999));
    assert!(
        document
            .elements()
            .arrow_route(second_start, dangling_end)
            .is_none()
    );
    assert_ne!(first_start.binding(), first_end.binding());

    // 极端长宽比：共享起点投影仍是有限坐标，不产生非法/自连接路线。
    let mut extreme = Session::new();
    extreme.execute(Command::AddShape {
        kind: ShapeKind::Ellipse,
        bounds: Rect::new(0.0, 0.0, 1_000_000.0, 1.0),
        style: Style::default(),
    });
    let source = extreme.selection().ids()[0];
    let shared = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(1.0, -0.5),
    };
    extreme.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Free(Point::new(2_000_000.0, 0.0)),
        style: Style::default(),
    });
    let first = extreme.selection().ids()[0];
    extreme.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: shared,
        end: ArrowEndpoint::Free(Point::new(500_000.0, -1_000_000.0)),
        style: Style::default(),
    });
    let second = extreme.selection().ids()[0];
    for id in [first, second] {
        let (start, end) = arrow_endpoints(&extreme, id);
        let (p, q) = extreme
            .doc()
            .elements()
            .arrow_points(start, end)
            .ok_or("极端比例下应可解析")?;
        assert!(p.x.is_finite() && p.y.is_finite() && q.x.is_finite() && q.y.is_finite());
        assert_ne!(start.binding(), end.binding(), "极端比例不能形成自连接");
        if let Some(route) = route_of(&extreme, id) {
            assert!(
                route
                    .iter()
                    .all(|point| point.x.is_finite() && point.y.is_finite())
            );
        }
    }
    Ok(())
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
        kind: ShapeKind::Ellipse,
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
fn circle_creation_and_eight_resize_handles_stay_square_while_ellipse_stretches()
-> Result<(), &'static str> {
    for kind in [ShapeKind::Circle, ShapeKind::Ellipse] {
        for (h, vdir) in resize::HANDLES {
            let ctx = egui::Context::default();
            let mut v = CanvasView::new();
            let mut s = Session::new();
            let circle = kind == ShapeKind::Circle;
            let a = egui::pos2(340.0, 230.0);
            let b = a + egui::vec2(-140.0, 60.0);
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
            let expected_height = if circle { 140.0 } else { 60.0 };
            let initial = Rect::new(200.0, 230.0, 340.0, 230.0 + expected_height);
            assert_eq!(
                v.placement.as_ref().map(|draft| draft.bounds),
                Some(initial),
                "创建预览"
            );
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Place(kind),
                vec![button(b, false)],
            );
            let id = s.selection().ids()[0];
            let bounds = |s: &Session| s.doc().elements().get(id).map(|element| element.bounds());
            assert_eq!(bounds(&s), Some(initial), "释放后保存相同尺寸");
            frame(&ctx, &mut v, &mut s, Tool::Select, vec![]);
            let from = resize::handle_position(v.screen_rect(Pos2::ZERO, initial), (h, vdir));
            let to = from + egui::vec2(60.0 * f32::from(h), 20.0 * f32::from(vdir));
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Select,
                vec![egui::Event::PointerMoved(from), button(from, true)],
            );
            frame(
                &ctx,
                &mut v,
                &mut s,
                Tool::Select,
                vec![egui::Event::PointerMoved(to)],
            );
            let resized = v.resizing.as_ref().ok_or("拖动手柄应生成拉伸预览")?.bounds;
            if circle {
                let side = if h == 0 { 160.0 } else { 200.0 };
                assert_eq!((resized.width(), resized.height()), (side, side));
                assert_eq!(
                    resize::handle_position(v.screen_rect(Pos2::ZERO, resized), (-h, -vdir)),
                    resize::handle_position(v.screen_rect(Pos2::ZERO, initial), (-h, -vdir))
                );
            } else {
                assert_eq!(
                    resized,
                    initial.resized((h, vdir), 60.0 * f64::from(h), 20.0 * f64::from(vdir), 32.0)
                );
            }
            assert_eq!(bounds(&s), Some(initial), "预览不写文档");
            frame(&ctx, &mut v, &mut s, Tool::Select, vec![button(to, false)]);
            assert_eq!(bounds(&s), Some(resized));
            s.undo();
            assert_eq!(bounds(&s), Some(initial));
        }
    }
    Ok(())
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
fn bound_arrow_body_drag_moves_both_ends_and_undo_restores_bindings() -> Result<(), &'static str> {
    for bind_both in [false, true] {
        let ctx = egui::Context::default();
        let mut v = CanvasView::new();
        let mut s = Session::new();
        let a = add_shape(&mut s, ShapeKind::Rect, 100.0);
        let b = add_shape(&mut s, ShapeKind::Rect, 480.0);
        let start = ArrowEndpoint::Bound(a);
        let end = if bind_both {
            ArrowEndpoint::Bound(b)
        } else {
            ArrowEndpoint::Free(Point::new(460.0, 132.0))
        };
        s.execute(Command::AddArrow {
            start,
            end,
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        let (a0, b0) = s
            .doc()
            .elements()
            .arrow_points(start, end)
            .ok_or("绑定箭头应有可见端点")?;
        let original = s.doc().clone();
        let mid = egui::pos2(350.0, 132.0);
        let moved = mid + egui::vec2(35.0, 100.0);
        let finish = mid + egui::vec2(40.0, 120.0);
        let step =
            |v: &mut CanvasView, s: &mut Session, events| frame(&ctx, v, s, Tool::Select, events);
        step(&mut v, &mut s, vec![]);
        step(
            &mut v,
            &mut s,
            vec![egui::Event::PointerMoved(mid), button(mid, true)],
        );
        step(&mut v, &mut s, vec![button(mid, false)]);
        assert_eq!(s.selection().ids(), &[id]);
        assert_eq!(
            s.doc().elements().iter().collect::<Vec<_>>(),
            original.elements().iter().collect::<Vec<_>>(),
            "单击不解绑"
        );
        step(&mut v, &mut s, vec![button(mid, true)]);
        step(&mut v, &mut s, vec![egui::Event::PointerMoved(moved)]);
        let preview = |q: Point| ArrowEndpoint::Free(Point::new(q.x + 35.0, q.y + 100.0));
        assert_eq!(v.arrow_preview(), Some((id, (preview(a0), preview(b0)))));
        step(&mut v, &mut s, vec![key_event(egui::Key::Escape)]);
        step(&mut v, &mut s, vec![button(moved, false)]);
        assert_eq!(arrow_endpoints(&s, id), (start, end));
        assert!(v.arrow_preview().is_none());
        step(
            &mut v,
            &mut s,
            vec![egui::Event::PointerMoved(mid), button(mid, true)],
        );
        step(&mut v, &mut s, vec![egui::Event::PointerMoved(moved)]);
        step(
            &mut v,
            &mut s,
            vec![egui::Event::PointerMoved(mid), button(mid, false)],
        );
        assert_eq!(arrow_endpoints(&s, id), (start, end), "移回原位不解绑");
        step(&mut v, &mut s, vec![button(mid, true)]);
        step(&mut v, &mut s, vec![egui::Event::PointerMoved(moved)]);
        assert_eq!(
            s.doc().elements().iter().collect::<Vec<_>>(),
            original.elements().iter().collect::<Vec<_>>(),
            "拖动预览不能提前解绑"
        );
        step(
            &mut v,
            &mut s,
            vec![egui::Event::PointerMoved(finish), button(finish, false)],
        );
        let offset = |q: Point| ArrowEndpoint::Free(Point::new(q.x + 40.0, q.y + 120.0));
        assert_eq!(arrow_endpoints(&s, id), (offset(a0), offset(b0)));
        for shape in [a, b] {
            assert_eq!(
                s.doc().elements().get(shape),
                original.elements().get(shape)
            );
        }
        let detached = s.doc().clone();
        s.undo();
        assert_eq!(
            s.doc().elements().iter().collect::<Vec<_>>(),
            original.elements().iter().collect::<Vec<_>>(),
            "一步撤销恢复位置和绑定"
        );
        s.redo();
        assert_eq!(
            s.doc().elements().iter().collect::<Vec<_>>(),
            detached.elements().iter().collect::<Vec<_>>()
        );
    }
    Ok(())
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
        Some((p(420.0, 132.0), p(240.0, 132.0), v.new_style.clone()))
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
        matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(ElementKind::Arrow{end:ArrowEndpoint::Fixed { target, .. },..}) if *target==shape)
    );
    s.execute(Command::Delete { ids: vec![shape] });
    assert!(s.doc().is_empty());
    s.undo();
    assert_eq!(visible(&s).map(|v| v.1), Some(p(270.0, 132.0)));
}

#[test]
fn grid_switch_hides_both_line_weights_at_multiple_zooms() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    let thin = color32(view.theme.palette.grid);
    let bold = color32(view.theme.palette.grid_bold);
    for (zoom, expected_visible) in [
        (0.25, [false, true]),
        (1.0, [true, true]),
        (2.0, [true, true]),
    ] {
        view.zoom = zoom;
        view.zoom_target = zoom;
        for (visible, expected) in [(true, expected_visible), (false, [false, false])] {
            view.preferences.show_grid = visible;
            let out = frame_output(&ctx, &mut view, &mut session, Tool::Select, vec![]);
            assert_eq!([thin, bold].map(|color| out.shapes.iter().any(|item|
                matches!(&item.shape, egui::Shape::LineSegment { stroke, .. } if stroke.color == color)
            )), expected, "zoom={zoom} visible={visible}");
            out.drop_without_applying_deltas();
        }
    }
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

    for zoom in [0.5, 1.0, 2.0] {
        let mut view = CanvasView::new();
        view.zoom = zoom;
        view.preferences.show_grid = false;
        view.preferences.snap_radius = 11.0;
        let mut source = Session::new();
        source.execute(Command::AddShape {
            kind: ShapeKind::Circle,
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
            style: Style::default(),
        });
        let id = source.selection().ids()[0];
        let corner = Point::new(5.0, 5.0);
        assert_eq!(
            view.arrow_endpoint_at(&source, corner.x, corner.y, None),
            Some(ArrowEndpoint::Free(corner))
        );
        assert_eq!(
            view.edited_arrow_endpoint_at(&source, corner, ElementId(999)),
            Some(ArrowEndpoint::Free(corner))
        );
        let near_edge = Point::new(200.0 + 10.0 / zoom, 100.0);
        assert_eq!(
            view.arrow_endpoint_at(&source, near_edge.x, near_edge.y, None),
            Some(ArrowEndpoint::Bound(id))
        );
        assert!(
            matches!(view.edited_arrow_endpoint_at(&source, near_edge, ElementId(999)),
            Some(ArrowEndpoint::Fixed { target, .. }) if target == id)
        );
        view.preferences.snap_radius = 9.0;
        assert_eq!(
            view.arrow_endpoint_at(&source, near_edge.x, near_edge.y, None),
            Some(ArrowEndpoint::Free(near_edge))
        );
        view.preferences.snap_radius = 0.0;
        let center = Point::new(100.0, 100.0);
        assert_eq!(
            view.arrow_endpoint_at(&source, center.x, center.y, None),
            Some(ArrowEndpoint::Free(center))
        );
        assert_eq!(
            view.edited_arrow_endpoint_at(&source, center, ElementId(999)),
            Some(ArrowEndpoint::Free(center))
        );
    }
}

fn shape_bounds(session: &Session, id: ElementId) -> Rect {
    session
        .doc()
        .elements()
        .get(id)
        .map_or(Rect::default(), |e| e.bounds())
}

fn arrow_endpoints(session: &Session, id: ElementId) -> (ArrowEndpoint, ArrowEndpoint) {
    let mut endpoints = None;
    if let Some(element) = session.doc().elements().get(id)
        && let ElementKind::Arrow { start, end, .. } = &element.kind
    {
        endpoints = Some((*start, *end));
    }
    assert!(endpoints.is_some(), "箭头应存在");
    endpoints.unwrap_or((
        ArrowEndpoint::Free(lineto_geom::Point::new(0.0, 0.0)),
        ArrowEndpoint::Free(lineto_geom::Point::new(0.0, 0.0)),
    ))
}

fn shape_draft(view: &CanvasView) -> shape_drag::ShapeDragDraft {
    assert!(view.shape_drag.is_some(), "应存在形状拖动草稿");
    view.shape_drag.unwrap_or_else(|| {
        shape_drag::ShapeDragDraft::new(
            ElementId(0),
            Rect::default(),
            lineto_geom::Point::new(0.0, 0.0),
            1.0,
        )
    })
}

fn add_shape_bounds(session: &mut Session, bounds: Rect) -> ElementId {
    session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds,
        style: Style::default(),
    });
    session.selection().ids()[0]
}

fn add_bound_arrow_to_free(
    session: &mut Session,
    shape: ElementId,
    free: lineto_geom::Point,
) -> ElementId {
    let before = session.doc().elements().len();
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(shape),
        end: ArrowEndpoint::Free(free),
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        before + 1,
        "AddArrow 应添加"
    );
    session.selection().ids()[0]
}

fn key_event(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn shape_drag_creates_draft_previews_and_keeps_document_and_redo_unchanged() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    session.execute(Command::Translate {
        ids: vec![id],
        dx: 10.0,
        dy: 0.0,
    });
    session.undo();
    assert!(session.history().can_redo());
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    let moved = egui::pos2(320.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(moved)],
    );
    let draft = shape_draft(&view);
    assert_eq!(draft.shape_id, id);
    assert_eq!(draft.original_bounds, Rect::new(100.0, 100.0, 240.0, 164.0));
    assert_eq!(draft.press_doc, lineto_geom::Point::new(170.0, 132.0));
    assert_eq!(draft.current_doc, lineto_geom::Point::new(320.0, 132.0));
    assert_eq!(draft.snap_threshold(), 14.0);
    assert_eq!(
        draft.preview_bounds(),
        Rect::new(250.0, 100.0, 390.0, 164.0)
    );
    assert_eq!(shape_x(&session, id), 100.0, "拖动中正式文档不得修改");
    assert!(session.history().can_redo(), "拖动中已有 Redo 不得被清空");

    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        view.draw_elements(ui.painter(), Pos2::ZERO, &session);
    });
    out.textures_delta.clear();
    let preview_centers: Vec<Pos2> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.width() == 140.0 && r.rect.height() == 64.0 => {
                Some(r.rect.center())
            }
            _ => None,
        })
        .collect();
    out.drop_without_applying_deltas();
    assert!(
        preview_centers
            .iter()
            .any(|c| c.distance(egui::pos2(320.0, 132.0)) < 0.01),
        "预览应绘制在草稿位置：{preview_centers:?}"
    );
    assert!(
        preview_centers
            .iter()
            .all(|c| c.distance(egui::pos2(170.0, 132.0)) > 0.01),
        "预览不应仍绘制在原始位置：{preview_centers:?}"
    );
    assert_eq!(shape_x(&session, id), 100.0, "预览不得修改正式文档");

    // 预览随第二次移动更新。
    let moved_again = egui::pos2(350.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(moved_again)],
    );
    assert_eq!(
        shape_draft(&view).preview_bounds(),
        Rect::new(280.0, 100.0, 420.0, 164.0)
    );
    // 回到起点释放：零位移不记录历史且保留 Redo。
    let start = egui::pos2(170.0, 132.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(start, false)],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(shape_x(&session, id), 100.0);
    assert!(session.history().can_redo());
    session.undo();
    assert!(session.doc().is_empty(), "拖动过程不得写入 History");
}

#[test]
fn shape_drag_release_commits_once_with_snap_and_undo_redo_restores_both() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 600.0);
    let free = lineto_geom::Point::new(395.0, 132.0);
    let arrow = add_bound_arrow_to_free(&mut session, b, free);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(320.0, 132.0);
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
    assert!(view.shape_drag.is_some());
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(free))
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert!(view.shape_drag.is_none(), "释放后草稿必须清除");
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(250.0, 100.0, 390.0, 164.0),
        "释放后形状应在预览最终位置"
    );
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "释放后应按 Engine 规划结果绑定箭头"
    );
    assert!(!session.history().can_redo());
    session.undo();
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(free)),
        "一次 Undo 应同时恢复形状和箭头"
    );
    assert!(session.history().can_redo());
    session.redo();
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(250.0, 100.0, 390.0, 164.0)
    );
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "一次 Redo 应同时恢复移动与绑定"
    );
}

#[test]
fn shape_drag_zero_displacement_release_adds_no_history() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let moved = egui::pos2(210.0, 132.0);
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
        vec![egui::Event::PointerMoved(moved)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start)],
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(start, false)],
    );
    assert_eq!(shape_x(&session, id), 100.0);
    session.undo();
    assert!(session.doc().is_empty(), "零位移释放不得写入 History");
}

#[test]
fn shape_drag_escape_cancels_without_document_change() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(230.0, 132.0);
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
    assert!(view.shape_drag.is_some());
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![key_event(egui::Key::Escape)],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(shape_x(&session, id), 100.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert_eq!(shape_x(&session, id), 100.0);
    session.undo();
    assert!(session.doc().is_empty());
}

#[test]
fn shape_drag_focus_loss_cancels_without_document_change() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(230.0, 132.0);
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
    assert!(view.shape_drag.is_some());
    let mut input = raw_input(vec![]);
    input.focused = false;
    ctx.run_ui(input, |ui| {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            view.show(
                ui,
                &mut session,
                &mut Toolbar {
                    active: Tool::Select,
                    ..Default::default()
                },
            )
        });
    })
    .drop_without_applying_deltas();
    assert!(view.shape_drag.is_none());
    assert_eq!(shape_x(&session, id), 100.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert_eq!(shape_x(&session, id), 100.0);
    session.undo();
    assert!(session.doc().is_empty());
}

#[test]
fn shape_drag_pointer_gone_cancels_without_document_change() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(230.0, 132.0);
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
    assert!(view.shape_drag.is_some());
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerGone],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(shape_x(&session, id), 100.0);
    session.undo();
    assert!(session.doc().is_empty());
}

#[test]
fn shape_drag_threshold_uses_locked_zoom_for_wide_and_tall_shapes() {
    let cases = [
        // (宽/高, zoom, 屏幕吸附距离, 自由端到最终轮廓距离, 是否应吸附)
        (false, 2.0, 14.0, 10.0, false),
        (false, 1.0, 14.0, 10.0, true),
        (false, 0.5, 14.0, 20.0, true),
        (false, 0.5, 14.0, 30.0, false),
        (true, 2.0, 14.0, 10.0, false),
        (true, 1.0, 14.0, 10.0, true),
        (true, 0.5, 14.0, 20.0, true),
        (true, 0.5, 14.0, 30.0, false),
        (false, 2.0, 24.0, 10.0, true),
        (true, 1.0, 0.0, -2.0, false),
    ];
    for (tall, zoom, radius, distance, should_bind) in cases {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        view.zoom = zoom;
        view.zoom_target = zoom;
        let mut session = Session::new();
        view.preferences.show_grid = false;
        view.preferences.snap_radius = radius;
        let (initial, final_bounds, press_doc, free, b_bounds) = if tall {
            (
                Rect::new(0.0, 0.0, 60.0, 240.0),
                Rect::new(100.0, 100.0, 160.0, 340.0),
                lineto_geom::Point::new(30.0, 120.0),
                lineto_geom::Point::new(160.0 + distance, 220.0),
                Rect::new(600.0, 100.0, 740.0, 340.0),
            )
        } else {
            (
                Rect::new(0.0, 0.0, 240.0, 60.0),
                Rect::new(100.0, 100.0, 340.0, 160.0),
                lineto_geom::Point::new(120.0, 30.0),
                lineto_geom::Point::new(340.0 + distance, 130.0),
                Rect::new(600.0, 100.0, 740.0, 160.0),
            )
        };
        let a = add_shape_bounds(&mut session, initial);
        let b = add_shape_bounds(&mut session, b_bounds);
        let arrow = add_bound_arrow_to_free(&mut session, b, free);
        frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
        let start = egui::pos2((press_doc.x * zoom) as f32, (press_doc.y * zoom) as f32);
        let end_doc = lineto_geom::Point::new(press_doc.x + 100.0, press_doc.y + 100.0);
        let end = egui::pos2((end_doc.x * zoom) as f32, (end_doc.y * zoom) as f32);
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
        let draft = shape_draft(&view);
        assert_eq!(draft.snap_threshold(), radius / zoom);
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![button(end, false)],
        );
        assert_eq!(shape_bounds(&session, a), final_bounds);
        let expected_end = if should_bind {
            ArrowEndpoint::Bound(a)
        } else {
            ArrowEndpoint::Free(free)
        };
        assert_eq!(
            arrow_endpoints(&session, arrow),
            (ArrowEndpoint::Bound(b), expected_end),
            "tall={tall} zoom={zoom} distance={distance}"
        );
    }
}

#[test]
fn shape_drag_zoom_change_during_drag_does_not_change_locked_threshold() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 600.0);
    // 距最终 A 右边界 10：zoom=1 锁定阈值 14 会吸附；若误用拖动后的 zoom=2（阈值 7）不会吸附。
    let free = lineto_geom::Point::new(400.0, 132.0);
    let arrow = add_bound_arrow_to_free(&mut session, b, free);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(320.0, 132.0);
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
    let draft = shape_draft(&view);
    assert_eq!(draft.snap_threshold(), 14.0);
    view.preferences.snap_radius = 0.0;
    // 拖动期间缩放按钮/滚轮被忽略，外部强制改 zoom 也不改变锁定阈值。
    view.nudge_zoom(1.25);
    assert_eq!(view.zoom_target, 1.0);
    view.zoom = 2.0;
    view.zoom_target = 2.0;
    let doc_point = lineto_geom::Point::new(320.0, 132.0);
    let release_screen = egui::pos2(
        (doc_point.x * view.zoom) as f32,
        (doc_point.y * view.zoom) as f32,
    );
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![
            egui::Event::PointerMoved(release_screen),
            button(release_screen, false),
        ],
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(250.0, 100.0, 390.0, 164.0)
    );
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "提交阈值必须使用 locked_zoom=1 的 14，而不是拖动中变化的 zoom=2"
    );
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
    let mut view = CanvasView::new();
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

#[test]
fn shape_drag_preview_selection_border_and_eight_handles_follow_preview_bounds() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let formal = Rect::new(100.0, 100.0, 240.0, 164.0);
    let accent = color32(view.theme.palette.selection);
    let formal_screen = view.screen_rect(Pos2::ZERO, formal);

    // 无 ShapeDragDraft：选中框和控制点使用正式 bounds。
    let out = frame_output(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    assert_painted_selection(&out, formal_screen, accent);
    drop_output(out);

    let start = egui::pos2(170.0, 132.0);
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    drop_output(out);

    // 向右下拖动：选中框、8 个控制点和形状预览全部使用同一份 preview_bounds。
    let moved = egui::pos2(230.0, 172.0);
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(moved)],
    );
    let preview = Rect::new(160.0, 140.0, 300.0, 204.0);
    assert_eq!(shape_draft(&view).preview_bounds(), preview);
    let preview_screen = view.screen_rect(Pos2::ZERO, preview);
    assert_painted_selection(&out, preview_screen, accent);
    assert!(
        !has_selection_border(&out, formal_screen, accent),
        "选中框不得继续留在原始位置"
    );
    drop_output(out);

    // 位移回到零：preview_bounds 与正式 bounds 完全一致，控制点也回到正式位置。
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start)],
    );
    assert_eq!(shape_draft(&view).preview_bounds(), formal);
    assert_painted_selection(&out, formal_screen, accent);
    drop_output(out);

    // 向左上拖动：选中框和控制点同步向左上移动。
    let upper_left = egui::pos2(120.0, 102.0);
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(upper_left)],
    );
    let preview_left_up = Rect::new(50.0, 70.0, 190.0, 134.0);
    assert_eq!(shape_draft(&view).preview_bounds(), preview_left_up);
    let preview_left_up_screen = view.screen_rect(Pos2::ZERO, preview_left_up);
    assert_painted_selection(&out, preview_left_up_screen, accent);
    assert!(
        !has_selection_border(&out, formal_screen, accent),
        "左上拖动时选中框不得留在原始位置"
    );
    drop_output(out);

    // Esc 取消：形状、选中框和 8 个控制点全部恢复正式 bounds。
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![key_event(egui::Key::Escape)],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(
        session.doc().elements().get(id).map(|e| e.bounds()),
        Some(formal)
    );
    assert_painted_selection(&out, formal_screen, accent);
    assert!(
        !has_selection_border(&out, preview_left_up_screen, accent),
        "Esc 取消后不得残留预览选中框"
    );
    drop_output(out);
}

#[test]
fn shape_drag_release_aligns_selection_border_and_handles_with_final_bounds() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let id = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let formal = Rect::new(100.0, 100.0, 240.0, 164.0);
    let accent = color32(view.theme.palette.selection);
    let formal_screen = view.screen_rect(Pos2::ZERO, formal);
    frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);

    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(230.0, 172.0);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(start), button(start, true)],
    );
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(end)],
    );
    drop_output(out);
    let final_bounds = Rect::new(160.0, 140.0, 300.0, 204.0);
    assert_eq!(shape_draft(&view).preview_bounds(), final_bounds);

    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(end), button(end, false)],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(
        session.doc().elements().get(id).map(|e| e.bounds()),
        Some(final_bounds)
    );
    let final_screen = view.screen_rect(Pos2::ZERO, final_bounds);
    assert_painted_selection(&out, final_screen, accent);
    assert!(
        !has_selection_border(&out, formal_screen, accent),
        "释放后选中框应与最终正式 bounds 一致"
    );
    drop_output(out);
}

#[test]
fn non_drag_resize_and_selection_keep_their_existing_geometry() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let _ = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let formal = Rect::new(100.0, 100.0, 240.0, 164.0);
    let accent = color32(view.theme.palette.selection);
    let formal_screen = view.screen_rect(Pos2::ZERO, formal);

    let out = frame_output(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    assert!(view.shape_drag.is_none());
    assert_painted_selection(&out, formal_screen, accent);
    drop_output(out);

    // 普通缩放控制点拖动仍使用 resizing 草稿 bounds，不受本次修复影响。
    let handle = resize::handle_position(formal_screen, (-1, -1));
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(handle), button(handle, true)],
    );
    let end = egui::pos2(80.0, 90.0);
    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(end)],
    );
    assert!(
        view.resizing.is_some(),
        "普通拖动控制点应进入 resizing 草稿"
    );
    let resizing_bounds = Rect::new(80.0, 90.0, 240.0, 164.0);
    let resizing_screen = view.screen_rect(Pos2::ZERO, resizing_bounds);
    assert_painted_selection(&out, resizing_screen, accent);
    assert!(
        !has_selection_border(&out, formal_screen, accent),
        "resizing 预览期间选中框应跟随 resizing 草稿"
    );
    drop_output(out);

    let out = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(end), button(end, false)],
    );
    assert!(view.resizing.is_none());
    assert_eq!(
        session.doc().elements().bounds(),
        Some(resizing_bounds),
        "普通调整大小仍应正常提交"
    );
    assert_painted_selection(&out, resizing_screen, accent);
    drop_output(out);
}
