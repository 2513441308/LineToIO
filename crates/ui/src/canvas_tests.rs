use super::*;
use lineto_doc::ShapeKind;
use lineto_engine::ArrowEndpointMode;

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

fn assert_rect_outline_point(point: Point, bounds: Rect, label: &str) {
    assert!(
        point.x.is_finite() && point.y.is_finite(),
        "{label}: 坐标必须有限 {point:?}"
    );
    let eps = 1e-6;
    assert!(
        point.x >= bounds.min_x - eps
            && point.x <= bounds.max_x + eps
            && point.y >= bounds.min_y - eps
            && point.y <= bounds.max_y + eps,
        "{label}: 起点不在矩形范围内 {point:?} {bounds:?}"
    );
    let on_edge = (point.x - bounds.min_x).abs() <= eps
        || (point.x - bounds.max_x).abs() <= eps
        || (point.y - bounds.min_y).abs() <= eps
        || (point.y - bounds.max_y).abs() <= eps;
    assert!(on_edge, "{label}: 起点不在矩形轮廓上 {point:?} {bounds:?}");
}

fn route_of(session: &Session, id: ElementId) -> Option<Vec<Point>> {
    let (start, end) = arrow_endpoints(session, id);
    session.doc().elements().arrow_route_for(id, start, end)
}

fn assert_painted_arrow_route(output: &egui::FullOutput, route: &[Point]) {
    let positions: Vec<_> = route
        .iter()
        .map(|p| egui::pos2(p.x as f32, p.y as f32))
        .collect();
    assert!(
        output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, .. } => points.as_slice() == positions,
            egui::Shape::Path(path) => path.points == positions,
            _ => false,
        }),
        "预览应画出松手后的路线 {route:?}"
    );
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
    let mut toolbar = Toolbar {
        active: tool,
        ..Default::default()
    };
    frame_with_toolbar(ctx, view, session, &mut toolbar, events)
}

fn frame_with_toolbar(
    ctx: &egui::Context,
    view: &mut CanvasView,
    session: &mut Session,
    toolbar: &mut Toolbar,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut output = ctx.run_ui(raw_input(events), |ui| {
        egui::CentralPanel::no_frame().show(ui, |ui| view.show(ui, session, toolbar));
    });
    output.textures_delta.clear();
    output
}

fn drag_with_toolbar(
    ctx: &egui::Context,
    view: &mut CanvasView,
    session: &mut Session,
    toolbar: &mut Toolbar,
    from: Pos2,
    to: Pos2,
) {
    for events in [
        vec![],
        vec![egui::Event::PointerMoved(from), button(from, true)],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
    ] {
        frame_with_toolbar(ctx, view, session, toolbar, events).drop_without_applying_deltas();
    }
}

#[test]
fn brush_laser_fades_without_editing_and_eraser_matches_cursor() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    view.new_style.brush.kind = BrushKind::Laser;
    view.new_style.stroke = [240, 53, 71, 255];
    let from = egui::pos2(160.0, 180.0);
    let to = egui::pos2(300.0, 180.0);
    let version = session.doc_version();
    let laser_ink = |out: egui::FullOutput| {
        let ink: Vec<_> = out
            .shapes
            .iter()
            .flat_map(|item| match &item.shape {
                egui::Shape::Mesh(mesh) => mesh.vertices.as_slice(),
                _ => &[],
            })
            .filter(|vertex| vertex.color.a() > 0 && (vertex.pos.y - from.y).abs() < 5.0)
            .map(|vertex| (vertex.pos.x, vertex.color.a()))
            .collect();
        out.drop_without_applying_deltas();
        ink
    };
    {
        let mut run = |time, events| {
            let mut input = raw_input(events);
            input.time = Some(time);
            let mut toolbar = Toolbar {
                active: Tool::Pen,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::no_frame()
                    .show(ui, |ui| view.show(ui, &mut session, &mut toolbar));
            });
            output.textures_delta.clear();
            output
        };
        run(1.0, vec![]).drop_without_applying_deltas();
        let down = run(
            1.05,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        assert_eq!(down.platform_output.cursor_icon, egui::CursorIcon::None);
        down.drop_without_applying_deltas();
        let full = laser_ink(run(
            1.1,
            vec![egui::Event::PointerMoved(to), button(to, false)],
        ));
        assert!(full.contains(&(from.x, 255)) && full.contains(&(to.x, 255)));
        let faded = laser_ink(run(1.6, vec![]));
        assert!(faded.iter().all(|&(x, _)| x > from.x + 20.0));
        assert!(faded.contains(&(to.x, 255)), "最新的末端应继续亮着");
        let near_end = laser_ink(run(1.9, vec![]));
        assert!(
            near_end
                .iter()
                .all(|&(x, alpha)| x > from.x + 100.0 && alpha < 255)
        );
        assert!(!near_end.is_empty());
        assert!(laser_ink(run(2.0, vec![])).is_empty());
    }
    assert_eq!(session.doc_version(), version);
    assert_eq!(session.doc().elements().len(), 0);

    let add = |session: &mut Session, y| {
        session.execute(Command::AddStroke {
            points: vec![Point::new(160.0, y), Point::new(300.0, y)],
            style: Style::default(),
        })
    };
    add(&mut session, 199.0);
    add(&mut session, 203.0);
    view.eraser_radius = 20.0;
    let center = egui::pos2(230.0, 180.0);
    let mut erase = |events| frame_output(&ctx, &mut view, &mut session, Tool::Eraser, events);
    let output = erase(vec![
        egui::Event::PointerMoved(center),
        button(center, true),
    ]);
    assert_eq!(output.platform_output.cursor_icon, egui::CursorIcon::None);
    assert!(output.shapes.iter().any(|item| {
        matches!(&item.shape, egui::Shape::Circle(circle)
            if circle.center == center && circle.radius == 20.0)
    }));
    output.drop_without_applying_deltas();
    erase(vec![button(center, false)]).drop_without_applying_deltas();
    assert_eq!(session.doc().elements().len(), 1);
    assert!(
        session
            .doc()
            .elements()
            .iter()
            .any(|e| e.bounds().center().y == 203.0)
    );
    session.undo();
    assert_eq!(session.doc().elements().len(), 2);
}

#[test]
fn brush_highlighter_retains_ink_at_fast_reversals_and_crossings() {
    let ctx = egui::Context::default();
    let mut session = Session::new();
    let mut view = CanvasView::new();
    let color = [237, 162, 13, 92];
    view.new_style.brush.kind = BrushKind::Highlighter;
    view.new_style.brush.smoothing = 65;
    view.new_style.stroke_width = 15.0;
    view.new_style.stroke = color;
    let a = egui::pos2(150.0, 160.0);
    let turn = egui::pos2(300.0, 160.0);
    let end = egui::pos2(300.0, 205.0);
    let mut run = |events| frame_output(&ctx, &mut view, &mut session, Tool::Pen, events);
    run(vec![]).drop_without_applying_deltas();
    run(vec![egui::Event::PointerMoved(a), button(a, true)]).drop_without_applying_deltas();
    run(vec![egui::Event::PointerMoved(turn)]).drop_without_applying_deltas();
    let preview = run(vec![
        egui::Event::PointerMoved(a),
        egui::Event::PointerMoved(egui::pos2(300.0, 115.0)),
        egui::Event::PointerMoved(end),
    ]);
    let released = run(vec![button(end, false)]);
    let ink = brush::color(color);
    let tip = turn + egui::vec2(4.5, 0.0);
    for frame in [preview, released] {
        let pixels_per_point = frame.pixels_per_point;
        let shapes = frame.shapes.clone();
        frame.drop_without_applying_deltas();
        let tessellated = ctx.tessellate(shapes, pixels_per_point);
        let painted_at = |point| {
            tessellated.iter().any(|primitive| {
                let egui::epaint::Primitive::Mesh(mesh) = &primitive.primitive else {
                    return false;
                };
                primitive.clip_rect.contains(point)
                    && mesh.indices.chunks_exact(3).any(|indices| {
                        let [a, b, c] = [indices[0], indices[1], indices[2]]
                            .map(|index| mesh.vertices[index as usize]);
                        if [a, b, c].iter().any(|v| v.color != ink) {
                            return false;
                        }
                        let side = |a: Pos2, b: Pos2| (b - a).rot90().dot(point - a);
                        let signs = [side(a.pos, b.pos), side(b.pos, c.pos), side(c.pos, a.pos)];
                        (b.pos - a.pos).rot90().dot(c.pos - a.pos).abs() > 0.001
                            && (signs.iter().all(|&s| s >= 0.0) || signs.iter().all(|&s| s <= 0.0))
                    })
            })
        };
        assert!(painted_at(tip), "荧光笔在快速折返后应保留端头");
        for point in [
            egui::pos2(200.0, 160.0),
            egui::pos2(300.0, 175.0),
            egui::pos2(300.0, 160.0),
        ] {
            assert!(painted_at(point), "荧光笔中间及交叉点应连续 {point:?}");
        }
    }
    assert_eq!(session.doc().elements().len(), 1);
}

#[test]
fn brush_styles_produce_distinct_ink_and_closed_fill() {
    use lineto_doc::BrushFill;

    let render = |kind, fill, closed| {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut session = Session::new();
        let mut points = vec![
            Point::new(140.0, 120.0),
            Point::new(240.0, 120.0),
            Point::new(240.0, 200.0),
            Point::new(140.0, 200.0),
        ];
        if closed {
            points.push(points[0]);
        }
        let mut style = Style {
            stroke: [43, 20, 47, 92],
            fill: [66, 96, 110, 160],
            stroke_width: 7.0,
            ..Default::default()
        };
        style.brush.kind = kind;
        style.brush.fill = fill;
        session.execute(Command::AddStroke { points, style });
        frame_output(&ctx, &mut view, &mut session, Tool::Select, vec![])
    };
    let ink = brush::color([43, 20, 47, 92]);
    let fill = brush::color([66, 96, 110, 160]);
    let highlighter = render(BrushKind::Highlighter, BrushFill::None, false);
    assert!(highlighter.shapes.iter().any(|item| {
        matches!(&item.shape, egui::Shape::Path(path)
            if path.stroke.color == egui::epaint::ColorMode::Solid(ink) && path.stroke.width == 7.0)
    }));
    highlighter.drop_without_applying_deltas();

    for (mode, closed) in [
        (BrushFill::Solid, true),
        (BrushFill::Hatch, true),
        (BrushFill::Solid, false),
    ] {
        let output = render(BrushKind::Crayon, mode, closed);
        let mut grain = false;
        let mut solid = false;
        let mut hatch = false;
        for item in &output.shapes {
            match &item.shape {
                egui::Shape::Mesh(mesh) => {
                    solid |= mesh.vertices.iter().any(|v| v.color == fill);
                    grain |= mesh
                        .vertices
                        .iter()
                        .filter(|v| v.color.a() > 0 && v.color.a() < ink.a())
                        .count()
                        > 30;
                }
                egui::Shape::LineSegment { stroke, .. } => hatch |= stroke.color == fill,
                _ => {}
            }
        }
        assert!(grain, "蜡笔应绘制随笔迹连续变化的颗粒");
        assert_eq!(solid, mode == BrushFill::Solid && closed);
        assert_eq!(hatch, mode == BrushFill::Hatch && closed);
        output.drop_without_applying_deltas();
    }
}

#[test]
fn brush_preview_matches_release_and_varies_with_motion() {
    let draw = |points: Vec<Pos2>| {
        let ctx = egui::Context::default();
        let mut session = Session::new();
        let mut view = CanvasView::new();
        view.new_style.stroke_width = 3.0;
        let mut run = |events| frame_output(&ctx, &mut view, &mut session, Tool::Pen, events);
        run(vec![]).drop_without_applying_deltas();
        run(vec![
            egui::Event::PointerMoved(points[0]),
            button(points[0], true),
        ])
        .drop_without_applying_deltas();
        let mesh = |out: egui::FullOutput| {
            let vertices = out
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Mesh(mesh) => Some(mesh.vertices.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            out.drop_without_applying_deltas();
            assert!(!vertices.is_empty(), "应生成连续的笔迹轮廓");
            vertices
        };
        let preview = mesh(run(points[1..]
            .iter()
            .copied()
            .map(egui::Event::PointerMoved)
            .collect()));
        let final_ink = mesh(run(vec![button(points[points.len() - 1], false)]));
        assert_eq!(preview, final_ink);
        assert!(final_ink.iter().all(|v| v.pos.is_finite()));
        final_ink
    };
    let line = |step| {
        draw(
            (0..=120)
                .step_by(step)
                .map(|x| egui::pos2(100.0 + x as f32, 180.0))
                .collect(),
        )
    };
    let thickness = |vertices: &[egui::epaint::Vertex]| {
        vertices
            .iter()
            .map(|v| (v.pos.y - 180.0).abs())
            .fold(0.0, f32::max)
    };
    let slow = line(2);
    let fast = line(20);
    assert!(thickness(&slow) > thickness(&fast) + 0.35);
    for x in [100.0, 220.0] {
        let tip: Vec<_> = slow.iter().copied().filter(|v| v.pos.x == x).collect();
        assert!(!tip.is_empty() && thickness(&tip) < thickness(&slow));
    }
    let corner = draw(vec![
        egui::pos2(100., 100.),
        egui::pos2(200., 100.),
        egui::pos2(200., 200.),
    ]);
    assert!(
        corner
            .iter()
            .any(|v| v.pos.distance(egui::pos2(200., 100.)) < 2.0)
    );
    let arc = draw(
        (0..=40)
            .map(|i| {
                let angle = i as f32 * std::f32::consts::PI / 40.0;
                egui::pos2(300., 300.) + Vec2::angled(angle) * 50.0
            })
            .collect(),
    );
    assert!(
        arc.iter()
            .all(|v| (v.pos.distance(egui::pos2(300., 300.)) - 50.0).abs() < 3.0)
    );
}

#[test]
fn continuous_connect_keeps_three_arrows_on_one_point_when_source_crosses_targets()
-> Result<(), String> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(710.0, 124.0, 876.0, 252.0));
    let targets = [
        (ShapeKind::Ellipse, Rect::new(344.0, 356.0, 382.0, 493.0)),
        (ShapeKind::Circle, Rect::new(495.0, 352.0, 626.0, 500.0)),
        (ShapeKind::Diamond, Rect::new(821.0, 373.0, 988.0, 545.0)),
    ];
    let mut target_ids = Vec::new();
    for (kind, bounds) in targets {
        session.execute(Command::AddShape {
            kind,
            bounds,
            style: Style::default(),
        });
        target_ids.push(session.selection().ids()[0]);
    }
    let mut toolbar = Toolbar {
        active: Tool::Connect,
        ..Default::default()
    };
    let mut ids = Vec::new();
    for ((x, y), target) in [(718.0, 220.0), (790.0, 188.0), (865.0, 243.0)]
        .into_iter()
        .zip(target_ids)
    {
        let center = shape_bounds(&session, target).center();
        drag_with_toolbar(
            &ctx,
            &mut view,
            &mut session,
            &mut toolbar,
            egui::pos2(x, y),
            egui::pos2(center.x as f32, center.y as f32),
        );
        assert_eq!(toolbar.active, Tool::Connect, "画完一条箭头仍能继续拉线");
        ids.push(session.selection().ids()[0]);
    }
    assert_eq!(session.doc().elements().len(), 7);
    assert_shared_arrows_coincident(&view, &session, &ids, source, "矩形在上方")?;
    let before = route_of(&session, ids[0]).ok_or("移动前路线应可见")?[0];
    toolbar.active = Tool::Select;
    drag_with_toolbar(
        &ctx,
        &mut view,
        &mut session,
        &mut toolbar,
        egui::pos2(793.0, 188.0),
        egui::pos2(670.0, 661.0),
    );
    assert!(shape_bounds(&session, source).min_y > 545.0);
    assert_shared_arrows_coincident(&view, &session, &ids, source, "矩形拖到下方")?;
    let after = route_of(&session, ids[0]).ok_or("移动后路线应可见")?[0];
    assert!(before.y < after.y);
    session.undo();
    assert_shared_arrows_coincident(&view, &session, &ids, source, "撤销移动")?;
    assert_eq!(
        route_of(&session, ids[0]).ok_or("撤销后路线应可见")?[0],
        before
    );
    Ok(())
}

#[test]
fn continuous_connect_prefers_the_source_shape_over_a_nearby_free_start() -> Result<(), &'static str>
{
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(500.0, 100.0, 650.0, 250.0));
    let left = add_shape_bounds(&mut session, Rect::new(260.0, 330.0, 340.0, 410.0));
    let right = add_shape_bounds(&mut session, Rect::new(720.0, 330.0, 800.0, 410.0));
    let free_start = ArrowEndpoint::Free(Point::new(496.0, 165.0));
    session.execute(Command::AddArrow {
        start: free_start,
        end: ArrowEndpoint::Free(Point::new(420.0, 160.0)),
        style: Style::default(),
    });
    let free_arrow = session.selection().ids()[0];
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(left),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    let mut toolbar = Toolbar {
        active: Tool::Connect,
        ..Default::default()
    };
    drag_with_toolbar(
        &ctx,
        &mut view,
        &mut session,
        &mut toolbar,
        egui::pos2(502.0, 165.0),
        egui::pos2(760.0, 370.0),
    );
    let second = session.selection().ids()[0];
    assert_ne!(first, second);
    assert_eq!(arrow_endpoints(&session, free_arrow).0, free_start);
    assert_eq!(
        arrow_endpoints(&session, second).1,
        ArrowEndpoint::Bound(right)
    );
    for id in [first, second] {
        assert!(session.doc().elements().arrow_start_is_shared(id));
    }
    assert_eq!(
        route_of(&session, first).ok_or("第一条线应可见")?[0],
        route_of(&session, second).ok_or("第二条线应可见")?[0],
    );
    Ok(())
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
            view.draw_elements(ui.painter(), Pos2::ZERO, &session, None);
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
    assert!(view.connection.is_none());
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
    assert!(view.connection.is_none());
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
        view.draw_elements(ui.painter(), Pos2::ZERO, &session, None)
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
fn resize_release_does_not_commit_after_target_changes() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let shape = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let start = egui::pos2(240.0, 164.0);
    let end = egui::pos2(340.0, 194.0);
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
    assert!(view.resizing.is_some());
    session.execute(Command::SetText {
        id: shape,
        text: "modified while dragging".into(),
    });
    let version = session.doc_version();
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert!(view.resizing.is_none());
    assert_eq!(
        shape_bounds(&session, shape),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(session.doc_version(), version);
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
    assert_painted_arrow_route(&during, &after);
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
fn gui_connect_from_same_source_shape_joins_shared_group_across_source_moves()
-> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 500.0, 450.0, 600.0));
    let left = add_shape_bounds(&mut session, Rect::new(200.0, 150.0, 280.0, 230.0));
    let right = add_shape_bounds(&mut session, Rect::new(520.0, 150.0, 600.0, 230.0));
    let drag = |view: &mut CanvasView,
                session: &mut Session,
                tool: Tool,
                from: egui::Pos2,
                to: egui::Pos2| {
        frame(&ctx, view, session, tool, vec![]);
        frame(
            &ctx,
            view,
            session,
            tool,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        frame(
            &ctx,
            view,
            session,
            tool,
            vec![egui::Event::PointerMoved(to)],
        );
        frame(&ctx, view, session, tool, vec![button(to, false)]);
    };
    let source_center = egui::pos2(400.0, 550.0);
    drag(
        &mut view,
        &mut session,
        Tool::Connect,
        source_center,
        egui::pos2(240.0, 190.0),
    );
    let first = session.selection().ids()[0];
    // 第二次仍从源矩形内部拖出，而不是精确点中第一根箭头的轮廓起点。
    drag(
        &mut view,
        &mut session,
        Tool::Connect,
        source_center,
        egui::pos2(560.0, 190.0),
    );
    let second = session.selection().ids()[0];
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(session.doc().elements().arrow_start_is_shared(second));
    let assert_display = |session: &Session, label: &str| -> Result<(), &'static str> {
        let starts: Vec<Point> = lineto_render::build(session.doc(), &[])
            .items
            .into_iter()
            .filter_map(|item| match item {
                DisplayItem::Arrow(arrow) => Some(arrow.start),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 2, "{label}: 应显示两根箭头");
        assert_eq!(
            starts[0], starts[1],
            "{label}: 两根箭头可见起点必须完全一致"
        );
        let source_bounds = shape_bounds(session, source);
        assert_rect_outline_point(starts[0], source_bounds, label);
        let expected = shared_average_point(
            source_bounds,
            ShapeKind::Rect,
            &[
                shape_bounds(session, left).center(),
                shape_bounds(session, right).center(),
            ],
        )
        .ok_or("目标方向应可求")?;
        assert_point_close(starts[0], expected, label);
        for id in [first, second] {
            let route = route_of(session, id).ok_or("箭头应有有效路线")?;
            assert!(
                route.iter().all(|p| p.x.is_finite() && p.y.is_finite()),
                "{label}: 路线不能含非有限坐标"
            );
        }
        Ok(())
    };
    assert_display(&session, "初始源形状位于目标下方")?;
    let initial_start = route_of(&session, first).ok_or("初始路线")?[0];

    // 用真实画布拖动源形状，从目标群体下方移动到上方。
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        source_center,
        egui::pos2(400.0, 90.0),
    );
    assert!(shape_bounds(&session, source).max_y < shape_bounds(&session, left).min_y);
    assert_display(&session, "GUI 拖动后源形状位于目标上方")?;
    let upper_start = route_of(&session, first).ok_or("上移后路线")?[0];
    assert!(!point_close_for_test(upper_start, initial_start));

    session.undo();
    assert_display(&session, "Undo 后回到源形状下方")?;
    assert_point_close(
        route_of(&session, first).ok_or("撤销后路线")?[0],
        initial_start,
        "Undo 后恢复原共享起点",
    );
    session.redo();
    assert_display(&session, "Redo 后回到源形状上方")?;
    assert_point_close(
        route_of(&session, first).ok_or("重做后路线")?[0],
        upper_start,
        "Redo 后恢复上方共享起点",
    );
    Ok(())
}

#[test]
fn gui_connect_from_existing_shared_start_keeps_new_arrow_in_group() -> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 500.0, 450.0, 600.0));
    let left = add_shape_bounds(&mut session, Rect::new(180.0, 150.0, 260.0, 230.0));
    let right = add_shape_bounds(&mut session, Rect::new(520.0, 150.0, 600.0, 230.0));
    let top = add_shape_bounds(&mut session, Rect::new(350.0, 260.0, 430.0, 330.0));
    let drag = |view: &mut CanvasView, session: &mut Session, from: egui::Pos2, to: egui::Pos2| {
        frame(&ctx, view, session, Tool::Connect, vec![]);
        frame(
            &ctx,
            view,
            session,
            Tool::Connect,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        frame(
            &ctx,
            view,
            session,
            Tool::Connect,
            vec![egui::Event::PointerMoved(to)],
        );
        frame(&ctx, view, session, Tool::Connect, vec![button(to, false)]);
    };
    // 第一根也通过真实 Canvas Connect 事件创建，而不是用 Command 构造共享数据。
    drag(
        &mut view,
        &mut session,
        egui::pos2(400.0, 550.0),
        egui::pos2(220.0, 190.0),
    );
    let first = session.selection().ids()[0];
    let first_start = route_of(&session, first).ok_or("首根箭头应有路线")?[0];
    drag(
        &mut view,
        &mut session,
        egui::pos2(first_start.x as f32, first_start.y as f32),
        egui::pos2(560.0, 190.0),
    );
    let second = session.selection().ids()[0];
    let shared_start = route_of(&session, second).ok_or("第二根箭头应有路线")?[0];
    let from = egui::pos2(shared_start.x as f32, shared_start.y as f32);
    let to = egui::pos2(390.0, 295.0);
    frame(&ctx, &mut view, &mut session, Tool::Connect, vec![]);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(from), button(from, true)],
    );
    let before = session.doc_version();
    let during = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![egui::Event::PointerMoved(to)],
    );
    assert_eq!(session.doc_version(), before);
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Connect,
        vec![button(to, false)],
    );
    let third = session.selection().ids()[0];
    let elements = session.doc().elements();
    for id in [first, second, third] {
        assert_painted_arrow_route(&during, &route_of(&session, id).ok_or("共享箭头应有路线")?);
        assert!(
            elements.arrow_start_is_shared(id),
            "复用共享起点应保持成员身份"
        );
        assert_eq!(
            arrow_endpoints(&session, id).0,
            arrow_endpoints(&session, first).0
        );
    }
    during.drop_without_applying_deltas();
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: -540.0,
    });
    let starts: Vec<Point> = lineto_render::build(session.doc(), &[])
        .items
        .into_iter()
        .filter_map(|item| match item {
            DisplayItem::Arrow(arrow) => Some(arrow.start),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 3);
    assert_eq!(starts[0], starts[1]);
    assert_eq!(starts[1], starts[2]);
    let source_bounds = shape_bounds(&session, source);
    assert_rect_outline_point(starts[0], source_bounds, "移动后共享起点轮廓");
    let expected = shared_average_point(
        source_bounds,
        ShapeKind::Rect,
        &[
            shape_bounds(&session, left).center(),
            shape_bounds(&session, right).center(),
            shape_bounds(&session, top).center(),
        ],
    )
    .ok_or("三目标共享方向应可求")?;
    assert_point_close(starts[0], expected, "三箭头共享起点");
    Ok(())
}

#[test]
fn shared_start_stays_coincident_across_source_and_target_direction_changes()
-> Result<(), &'static str> {
    let mut session = Session::new();
    let original_source = Rect::new(350.0, 500.0, 450.0, 600.0);
    let source = add_shape_bounds(&mut session, original_source);
    let left = add_shape_bounds(&mut session, Rect::new(180.0, 150.0, 260.0, 230.0));
    let right = add_shape_bounds(&mut session, Rect::new(540.0, 150.0, 620.0, 230.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(-1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(source),
        end: ArrowEndpoint::Bound(left),
        style: Style::default(),
    });
    let first = session.selection().ids()[0];
    session.execute(Command::AddArrowWithSharedStart {
        existing_id: first,
        start: fixed,
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let second = session.selection().ids()[0];
    session.execute(Command::AddArrow {
        start: fixed,
        end: ArrowEndpoint::Bound(left),
        style: Style::default(),
    });
    let ordinary = session.selection().ids()[0];
    assert!(session.doc().elements().arrow_start_is_shared(first));
    assert!(session.doc().elements().arrow_start_is_shared(second));
    assert!(!session.doc().elements().arrow_start_is_shared(ordinary));
    assert_eq!(
        arrow_endpoints(&session, first),
        arrow_endpoints(&session, ordinary)
    );

    let assert_state = |session: &Session, label: &str| -> Result<(), &'static str> {
        let elements = session.doc().elements();
        let source_bounds = shape_bounds(session, source);
        let left_bounds = shape_bounds(session, left);
        let right_bounds = shape_bounds(session, right);
        let expected = shared_average_point(
            source_bounds,
            ShapeKind::Rect,
            &[left_bounds.center(), right_bounds.center()],
        )
        .or_else(|| elements.fixed_endpoint_point(source, Point::new(-1.0, 0.0)))
        .ok_or("共享方向应可求")?;
        let first_route = route_of(session, first).ok_or("首根共享箭头应有路线")?;
        let second_route = route_of(session, second).ok_or("第二根共享箭头应有路线")?;
        let ordinary_route = route_of(session, ordinary).ok_or("普通 Fixed 箭头应有路线")?;
        assert_eq!(
            first_route[0], second_route[0],
            "{label}: 同组共享起点必须完全相等"
        );
        assert_rect_outline_point(first_route[0], source_bounds, &format!("{label} 共享起点"));
        for (route, target_bounds, route_label) in [
            (&first_route, left_bounds, "首根"),
            (&second_route, right_bounds, "第二根"),
            (&ordinary_route, left_bounds, "普通 Fixed"),
        ] {
            assert!(
                route.len() >= 2,
                "{label} {route_label}: 路线至少包含两个点"
            );
            assert!(
                route.iter().all(|p| p.x.is_finite() && p.y.is_finite()),
                "{label} {route_label}: 路线不得包含 NaN 或 Infinity"
            );
            assert_rect_outline_point(
                route[0],
                source_bounds,
                &format!("{label} {route_label} 源轮廓起点"),
            );
            assert_rect_outline_point(
                *route.last().ok_or("路线终点缺失")?,
                target_bounds,
                &format!("{label} {route_label} 目标轮廓终点"),
            );
        }
        assert_point_close(first_route[0], expected, &format!("{label} 共享起点"));
        assert_point_close(second_route[0], expected, &format!("{label} 共享起点"));
        let static_start = elements
            .fixed_endpoint_point(source, Point::new(-1.0, 0.0))
            .ok_or("普通固定方向应可解析")?;
        let (first_start, first_end) = arrow_endpoints(session, first);
        let (second_start, second_end) = arrow_endpoints(session, second);
        let (ordinary_start, ordinary_end) = arrow_endpoints(session, ordinary);
        let (ordinary_point, _) = elements
            .arrow_points_for(ordinary, ordinary_start, ordinary_end)
            .ok_or("普通 Fixed 端点应可解析")?;
        assert_point_close(
            ordinary_point,
            static_start,
            &format!("{label} 普通静态起点"),
        );
        if !point_close_for_test(expected, static_start) {
            assert!(
                !point_close_for_test(first_route[0], ordinary_point),
                "{label}: 普通 Fixed 不得错误参与共享计算"
            );
        }
        assert_eq!(first_start, second_start);
        assert_eq!(first_start, ordinary_start);
        assert_eq!(first_start.binding(), Some(source));
        assert_eq!(first_end.binding(), Some(left));
        assert_eq!(second_end.binding(), Some(right));
        assert_eq!(ordinary_end.binding(), Some(left));
        let display_starts: Vec<Point> = lineto_render::build(session.doc(), &[])
            .items
            .into_iter()
            .filter_map(|item| match item {
                DisplayItem::Arrow(arrow) => Some(arrow.start),
                _ => None,
            })
            .collect();
        assert_eq!(display_starts.len(), 3, "{label}: 应显示三根箭头");
        assert_eq!(
            display_starts[0], display_starts[1],
            "{label}: 渲染共享起点必须完全相等"
        );
        assert_eq!(
            display_starts[0], first_route[0],
            "{label}: 渲染起点应与路由起点一致"
        );
        assert_rect_outline_point(
            display_starts[2],
            source_bounds,
            &format!("{label} 渲染普通 Fixed 起点"),
        );
        Ok(())
    };

    assert_state(&session, "初始源形状位于目标群体下方")?;
    let initial_start = route_of(&session, first).ok_or("初始路线")?[0];

    // 下方到上方，再回到下方。
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: -540.0,
    });
    assert_state(&session, "源形状位于目标群体上方")?;
    let upper_start = route_of(&session, first).ok_or("上方路线")?[0];
    assert!(!point_close_for_test(upper_start, initial_start));
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 0.0,
        dy: 540.0,
    });
    assert_state(&session, "源形状回到目标群体下方")?;

    // 左右移动，目标群体相对源形状方向改变。
    session.execute(Command::Translate {
        ids: vec![source],
        dx: -500.0,
        dy: 0.0,
    });
    assert_state(&session, "源形状位于目标群体左下方")?;
    session.execute(Command::Translate {
        ids: vec![source],
        dx: 1000.0,
        dy: 0.0,
    });
    assert_state(&session, "源形状位于目标群体右下方")?;
    session.execute(Command::Translate {
        ids: vec![source],
        dx: -500.0,
        dy: 0.0,
    });

    // 连续多次移动，逐状态检查最终几何始终一致。
    let mut previous = (0.0, 0.0);
    for step in 0..12 {
        let angle = step as f64 * std::f64::consts::TAU / 12.0;
        let desired = (80.0 * angle.cos(), 100.0 * angle.sin());
        session.execute(Command::Translate {
            ids: vec![source],
            dx: desired.0 - previous.0,
            dy: desired.1 - previous.1,
        });
        assert_state(&session, &format!("连续移动第 {step} 步"))?;
        previous = desired;
    }
    session.execute(Command::Translate {
        ids: vec![source],
        dx: -previous.0,
        dy: -previous.1,
    });
    assert_state(&session, "连续移动恢复原位")?;

    // 目标分别位于源形状左右两侧，平均方向退化时仍共用同一起点。
    session.execute(Command::Resize {
        id: left,
        bounds: Rect::new(-300.0, 510.0, -220.0, 590.0),
    });
    session.execute(Command::Resize {
        id: right,
        bounds: Rect::new(880.0, 510.0, 960.0, 590.0),
    });
    assert_state(&session, "目标位于源形状左右两侧")?;

    // 目标位于源形状同一侧且不对称。
    session.execute(Command::Resize {
        id: source,
        bounds: original_source,
    });
    session.execute(Command::Resize {
        id: left,
        bounds: Rect::new(620.0, 120.0, 700.0, 180.0),
    });
    session.execute(Command::Resize {
        id: right,
        bounds: Rect::new(760.0, 260.0, 820.0, 320.0),
    });
    assert_state(&session, "目标同侧不对称")?;
    let asymmetric_start = route_of(&session, first).ok_or("同侧路线")?[0];

    // 移动其中一个目标后重新计算共享起点。
    session.execute(Command::Resize {
        id: right,
        bounds: Rect::new(760.0, 420.0, 820.0, 480.0),
    });
    assert_state(&session, "移动目标后共享起点重算")?;
    let moved_target_start = route_of(&session, first).ok_or("目标移动后路线")?[0];
    assert!(!point_close_for_test(moved_target_start, asymmetric_start));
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
    let before = session.doc_version();
    let during = frame_output(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![egui::Event::PointerMoved(to)],
    );
    assert_eq!(session.doc_version(), before);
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
    assert_painted_arrow_route(&during, &split_route);
    for id in [first, third] {
        assert_painted_arrow_route(&during, &route_of(&session, id).ok_or("共享箭头应有路线")?);
    }
    during.drop_without_applying_deltas();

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
    let end = Point::new(172.0, 300.0);
    v.resizing = ResizeGesture::begin(&s, a, (0, 1), Point::new(172.0, 204.0));
    assert!(v.resizing.is_some());
    if let Some(draft) = v.resizing.as_mut() {
        draft.update(end);
    }
    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        v.draw_elements(ui.painter(), Pos2::ZERO, &s, None)
    });
    out.textures_delta.clear();
    assert!(out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::LineSegment{points,..} if *points==[egui::pos2(172.0,300.0),egui::pos2(172.0,350.0)])));
    out.drop_without_applying_deltas();
    assert_eq!(
        s.doc().elements().get(a).map(|e| e.bounds().max_y),
        Some(204.0)
    );
    if let Some(draft) = v.resizing.take() {
        draft.finish(&mut s, end);
    }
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
    assert!(v.connection.is_none());
    assert_eq!(s.doc().elements().len(), 2);
    assert!(s.history().can_redo());
    assert!(s.doc().elements().get(b).is_some());
}

#[test]
fn drag_creation_stays_active_and_manual_selection_shows_eight_handles() {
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
                assert_eq!(toolbar.active, Tool::Place(kind), "释放后保留绘图工具");
                let expected = Rect::new(160.0 / zoom, 160.0 / zoom, 360.0 / zoom, 280.0 / zoom);
                assert_eq!(s.doc().elements().bounds(), Some(expected));
                toolbar.active = Tool::Select;
                let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
                    egui::CentralPanel::no_frame().show(ui, |ui| v.show(ui, &mut s, &mut toolbar));
                });
                out.textures_delta.clear();
                let handles=out.shapes.iter().filter(|c|matches!(&c.shape,egui::Shape::Rect(r) if r.rect.size()==egui::Vec2::splat(8.0) && r.stroke.width>0.0)).count();
                assert_eq!(handles, 8, "手动切回选择后显示八个手柄");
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
        assert_eq!(tool.active, Tool::Place(ShapeKind::Ellipse));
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
                v.placement.as_ref().map(PlacementGesture::bounds),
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
            let resized = v
                .resizing
                .as_ref()
                .ok_or("拖动手柄应生成拉伸预览")?
                .preview_bounds();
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
fn reverse_marquee_drag_matches_headless_selection_without_editing_document() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let first = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let second = add_shape(&mut session, ShapeKind::Rect, 260.0);
    add_shape(&mut session, ShapeKind::Rect, 500.0);
    let before = session.doc_version();
    let start = egui::pos2(280.0, 190.0);
    let end = egui::pos2(80.0, 80.0);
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
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert_eq!(session.selection().ids(), &[first, second]);
    let headless =
        lineto_engine::elements_in_marquee(session.doc(), Rect::new(80.0, 80.0, 280.0, 190.0));
    assert_eq!(session.selection().ids(), headless);
    assert_eq!(session.doc_version(), before);
}

#[test]
fn draft_tools_match_headless_coordinates_and_one_undo() -> Result<(), &'static str> {
    use lineto_engine::SmartPenGesture;
    for tool in [
        Tool::Place(ShapeKind::Circle),
        Tool::Frame,
        Tool::Pen,
        Tool::Eraser,
        Tool::Connect,
        Tool::SmartPen,
    ] {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut desktop = Session::new();
        let mut headless = Session::new();
        let mut baseline = Document::new();
        if tool == Tool::Eraser {
            let id = baseline.alloc_id();
            baseline.add(lineto_doc::Element {
                id,
                name: String::new(),
                kind: ElementKind::Stroke {
                    points: vec![Point::new(225.0, 165.0), Point::new(275.0, 165.0)],
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        desktop.load(baseline.clone());
        headless.load(baseline.clone());
        let points: &[(f64, f64)] = match tool {
            Tool::Place(_) | Tool::Frame => &[(310.0, 250.0), (270.0, 210.0), (200.0, 165.0)],
            Tool::SmartPen => &[
                (310.0, 260.0),
                (455.0, 260.0),
                (455.0, 350.0),
                (310.0, 350.0),
                (310.0, 260.0),
            ],
            _ => &[(180.0, 165.0), (240.0, 165.0), (330.0, 165.0)],
        };
        let screen = |(x, y): (f64, f64)| egui::pos2(x as f32, y as f32);
        let point = |(x, y)| Point::new(x, y);
        let start = point(points[0]);
        let end = point(points[points.len() - 1]);
        let style = view.new_style.clone();
        let tol = HitTolerance::default();
        let snap = view.preferences.snap_radius;
        let outcome = match tool {
            Tool::Frame | Tool::Place(_) => {
                let kind = match tool {
                    Tool::Place(kind) => PlacementKind::Shape(kind),
                    _ => PlacementKind::Frame,
                };
                let mut g =
                    PlacementGesture::begin(&headless, kind, start).ok_or("placement draft")?;
                g.update(point(points[1]));
                g.finish(&mut headless, end, style)
            }
            Tool::Pen => {
                let mut g = PenGesture::begin(&headless, start, style).ok_or("pen draft")?;
                for &at in &points[1..] {
                    g.update(point(at));
                }
                g.finish(&mut headless)
            }
            Tool::Eraser => {
                let mut g = EraserGesture::begin(&headless, start).ok_or("eraser draft")?;
                for &at in points {
                    g.update(&headless, point(at), f64::from(view.eraser_radius));
                }
                g.finish(&mut headless)
            }
            Tool::Connect => {
                let g = ConnectionGesture::begin(&headless, start, &tol, snap, 8.0)
                    .ok_or("connect draft")?;
                g.finish(&mut headless, end, &tol, snap, style)
            }
            Tool::SmartPen => {
                let mut g = SmartPenGesture::begin(&headless, start).ok_or("smart pen draft")?;
                for &at in &points[1..] {
                    g.sample(point(at), 1.0, false)?;
                }
                g.finish(&mut headless, &view.smart_pen_styles)
            }
            _ => return Err("tool not covered"),
        };
        assert!(
            matches!(outcome, CommandOutcome::Applied { .. }),
            "{tool:?}: {outcome:?}"
        );
        frame(&ctx, &mut view, &mut desktop, tool, vec![]);
        let at = screen(points[0]);
        frame(
            &ctx,
            &mut view,
            &mut desktop,
            tool,
            vec![egui::Event::PointerMoved(at), button(at, true)],
        );
        for &at in &points[1..] {
            frame(
                &ctx,
                &mut view,
                &mut desktop,
                tool,
                vec![egui::Event::PointerMoved(screen(at))],
            );
        }
        assert!(
            desktop
                .doc()
                .elements()
                .iter()
                .eq(baseline.elements().iter()),
            "preview {tool:?}"
        );
        frame(
            &ctx,
            &mut view,
            &mut desktop,
            tool,
            vec![button(screen(points[points.len() - 1]), false)],
        );
        assert!(
            desktop
                .doc()
                .elements()
                .iter()
                .eq(headless.doc().elements().iter()),
            "release {tool:?}"
        );
        desktop.undo();
        headless.undo();
        assert!(
            desktop
                .doc()
                .elements()
                .iter()
                .eq(baseline.elements().iter()),
            "undo {tool:?}"
        );
        assert!(
            headless
                .doc()
                .elements()
                .iter()
                .eq(baseline.elements().iter()),
            "headless undo {tool:?}"
        );
        assert!(!desktop.history().can_undo() && !headless.history().can_undo());
    }
    Ok(())
}

#[test]
fn creation_and_ink_drafts_do_not_commit_after_escape_modal_loss_or_replacement() {
    for tool in [
        Tool::Place(ShapeKind::Rect),
        Tool::Frame,
        Tool::Connect,
        Tool::Pen,
        Tool::SmartPen,
        Tool::Eraser,
    ] {
        for interruption in 0..4 {
            let ctx = egui::Context::default();
            let mut view = CanvasView::new();
            let mut session = Session::new();
            let start = egui::pos2(180.0, 160.0);
            let end = egui::pos2(285.0, 230.0);
            if tool == Tool::Eraser {
                let mut ink =
                    PenGesture::begin(&session, Point::new(220.0, 190.0), Style::default());
                if let Some(draft) = &mut ink {
                    draft.update(Point::new(240.0, 190.0));
                }
                if let Some(draft) = ink {
                    draft.finish(&mut session);
                }
                session.load(session.doc().clone());
            }
            frame(&ctx, &mut view, &mut session, tool, vec![]);
            frame(
                &ctx,
                &mut view,
                &mut session,
                tool,
                vec![egui::Event::PointerMoved(start), button(start, true)],
            );
            let moves = if tool == Tool::SmartPen {
                vec![
                    egui::pos2(285.0, 160.0),
                    end,
                    egui::pos2(180.0, 230.0),
                    start,
                ]
            } else {
                vec![end]
            };
            for at in moves {
                frame(
                    &ctx,
                    &mut view,
                    &mut session,
                    tool,
                    vec![egui::Event::PointerMoved(at)],
                );
            }
            assert!(
                view.placement.is_some()
                    || view.frame_creation.is_some()
                    || view.ink.is_some()
                    || view.connection.is_some()
                    || view.has_smart_pen_draft(),
                "{tool:?}"
            );
            let events = match interruption {
                0 => vec![key_event(egui::Key::Escape)],
                1 => vec![egui::Event::PointerGone],
                2 => {
                    view.overlay_input_blocked = true;
                    Vec::new()
                }
                _ => {
                    session.load(Document::new());
                    Vec::new()
                }
            };
            let before = session.doc().clone();
            let version = session.doc_version();
            frame(&ctx, &mut view, &mut session, tool, events);
            view.overlay_input_blocked = false;
            let release = if tool == Tool::SmartPen { start } else { end };
            frame(
                &ctx,
                &mut view,
                &mut session,
                tool,
                vec![button(release, false)],
            );
            assert!(
                session.doc().elements().iter().eq(before.elements().iter()),
                "{tool:?} interruption={interruption}"
            );
            assert_eq!(session.doc_version(), version);
            assert!(!session.history().can_undo());
        }
    }
}

#[test]
fn formal_layers_agree_in_scene_export_selection_and_index()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_doc::LayerId;
    use lineto_engine::{QueryIndex, ShapeHitMode};
    let mut session = Session::new();
    let parent = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let overlap = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let right = add_shape(&mut session, ShapeKind::Rect, 475.0);
    for (id, text) in [
        (parent, "layer-parent"),
        (overlap, "layer-overlap"),
        (right, "layer-right"),
    ] {
        session.execute(Command::SetText {
            id,
            text: text.into(),
        });
    }
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(parent),
        end: ArrowEndpoint::Bound(right),
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    session.execute(Command::CreateDocumentLayer {
        name: "前景".into(),
    });
    let layer = session.last_change().ok_or("layer receipt")?.layers_changed[0];
    let stale = QueryIndex::build(&session).ok_or("index unavailable")?;
    session.execute(Command::MoveToDocumentLayer {
        ids: vec![parent],
        layer,
    });
    let moved = session.last_change().ok_or("move receipt")?;
    assert_eq!(moved.layer_membership_changed, vec![parent]);
    assert!(moved.modified.is_empty() && moved.invalidated.contains(&arrow));
    let center = Point::new(170.0, 132.0);
    let route = Point::new(350.0, 132.0);
    let t = HitTolerance::default();
    let point_hit = |s: &Session, p| lineto_engine::hit_test(s.doc(), p, &t);
    let svg = |s: &Session| lineto_render::Scene::from_document(s.doc()).svg_sample();
    assert_eq!(point_hit(&session, center), Some(parent));
    assert_eq!(point_hit(&session, route), Some(arrow));
    assert_eq!(
        stale.hit_test(&session, center, &t, ShapeHitMode::Bounds),
        Some(parent)
    );
    assert_eq!(
        session.doc().elements().element_layer(arrow),
        LayerId::DEFAULT
    );
    let art = svg(&session)?;
    assert!(
        art.find("layer-overlap").ok_or("missing overlay")?
            < art.find("layer-parent").ok_or("missing parent")?
    );
    session.execute(Command::ReorderDocumentLayer { id: layer, to: 0 });
    assert!(
        session
            .last_change()
            .ok_or("order receipt")?
            .layer_order_changed
    );
    assert_eq!(point_hit(&session, center), Some(overlap));
    let rebuilt = QueryIndex::build(&session).ok_or("rebuilt index unavailable")?;
    assert_eq!(
        rebuilt.hit_test(&session, center, &t, ShapeHitMode::Bounds),
        Some(overlap)
    );
    assert_eq!(rebuilt.snap_shape_at(&session, center, 4.0), Some(overlap));
    let art = svg(&session)?;
    assert!(
        art.find("layer-parent").ok_or("missing parent")?
            < art.find("layer-overlap").ok_or("missing overlay")?
    );
    let mut state = session
        .doc()
        .elements()
        .layer(layer)
        .ok_or("missing layer")?
        .clone();
    session.selection_mut().set(vec![parent, arrow, overlap]);
    state.visible = false;
    session.execute(Command::UpdateDocumentLayer(state.clone()));
    assert_eq!(session.selection().ids(), &[overlap]);
    assert_eq!(point_hit(&session, route), None);
    assert_eq!(
        rebuilt.hit_test(&session, route, &t, ShapeHitMode::Bounds),
        None
    );
    let hidden = svg(&session)?;
    assert!(!hidden.contains("layer-parent"));
    assert!(!hidden.contains("class=\"arrow\""));
    assert_eq!(
        arrow_endpoints(&session, arrow),
        (ArrowEndpoint::Bound(parent), ArrowEndpoint::Bound(right))
    );
    assert!(
        session
            .last_change()
            .ok_or("hide receipt")?
            .invalidated
            .contains(&arrow)
    );
    assert_eq!(
        session.execute(Command::SetText {
            id: parent,
            text: "must not edit".into()
        }),
        CommandOutcome::Rejected {
            reason: "hidden_target"
        }
    );
    session.undo();
    assert_eq!(point_hit(&session, route), Some(arrow));
    session.redo();
    assert_eq!(point_hit(&session, route), None);
    state.visible = true;
    state.locked = true;
    session.execute(Command::UpdateDocumentLayer(state));
    assert_eq!(point_hit(&session, route), Some(arrow));
    assert_eq!(
        session.execute(Command::SetText {
            id: parent,
            text: "must not edit".into()
        }),
        CommandOutcome::Rejected { reason: "locked" }
    );
    let version = session.doc_version();
    session.execute(Command::Delete { ids: vec![parent] });
    assert_eq!(session.doc_version(), version);
    assert!(session.doc().elements().is_locked(parent));
    assert!(ResizeGesture::target_bounds(&session, parent).is_none());
    Ok(())
}

#[test]
fn query_index_matches_full_scan_after_reopening_a_bound_and_clipped_document()
-> Result<(), Box<dyn std::error::Error>> {
    use lineto_engine::{MarqueeMode, QueryIndex, ShapeHitMode};
    let mut session = Session::new();
    let a = add_shape(&mut session, ShapeKind::Diamond, 100.0);
    let b = add_shape(&mut session, ShapeKind::Rect, 475.0);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(b),
        style: Style::default(),
    });
    let arrow = session.selection().ids()[0];
    session.execute(Command::AddFrame {
        bounds: Rect::new(90.0, 80.0, 625.0, 178.0),
    });
    let frame = session.selection().ids()[0];
    let old = QueryIndex::build(&session).ok_or("old index unavailable")?;
    let file = std::env::temp_dir().join(format!("b3-query-roundtrip-{}.lto", std::process::id()));
    lineto_io::save(&file, session.doc())?;
    let loaded = lineto_io::open(&file)?;
    std::fs::remove_file(file)?;
    session.load(loaded);
    assert!(!old.is_current(&session));
    let rebuilt = QueryIndex::build(&session).ok_or("reopened index unavailable")?;
    let t = HitTolerance::default();
    let point = Point::new(350.0, 132.0);
    assert_eq!(
        rebuilt.hit_test(&session, point, &t, ShapeHitMode::Bounds),
        Some(arrow)
    );
    assert_eq!(
        old.hit_test(&session, point, &t, ShapeHitMode::Bounds),
        Some(arrow)
    );
    assert_eq!(
        session.doc().elements().frame_of(arrow).map(|(id, _)| id),
        Some(frame)
    );
    for area in [
        Rect::new(100.0, 100.0, 112.0, 112.0),
        Rect::new(345.0, 125.0, 365.0, 140.0),
        Rect::new(80.0, 70.0, 630.0, 185.0),
    ] {
        let scan = lineto_engine::elements_in_marquee_with_mode(
            session.doc(),
            area,
            MarqueeMode::Geometry,
        );
        assert_eq!(
            rebuilt.elements_in_marquee_with_mode(&session, area, MarqueeMode::Geometry),
            scan
        );
        assert_eq!(
            old.elements_in_marquee_with_mode(&session, area, MarqueeMode::Geometry),
            scan
        );
    }
    Ok(())
}

#[test]
fn interrupted_marquee_never_commits_on_a_later_release() {
    for interruption in ["escape", "pointer_gone", "modal", "replacement"] {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut session = Session::new();
        add_shape(&mut session, ShapeKind::Rect, 100.0);
        let start = egui::pos2(260.0, 190.0);
        let end = egui::pos2(85.0, 80.0);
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
        assert!(view.marquee.is_some());
        let events = match interruption {
            "escape" => vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            "pointer_gone" => vec![egui::Event::PointerGone],
            "modal" => {
                view.overlay_input_blocked = true;
                Vec::new()
            }
            _ => {
                session.load(session.doc().clone());
                Vec::new()
            }
        };
        let before = session.doc_version();
        frame(&ctx, &mut view, &mut session, Tool::Select, events);
        assert!(view.marquee.is_none(), "{interruption}");
        view.overlay_input_blocked = false;
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![button(end, false)],
        );
        assert!(session.selection().ids().is_empty(), "{interruption}");
        assert_eq!(session.doc_version(), before, "{interruption}");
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
fn stale_arrow_edit_cannot_commit_after_bound_shape_moves() {
    for press in [egui::pos2(340.0, 132.0), egui::pos2(440.0, 132.0)] {
        let ctx = egui::Context::default();
        let mut view = CanvasView::new();
        let mut session = Session::new();
        let shape = add_shape(&mut session, ShapeKind::Rect, 100.0);
        let start = ArrowEndpoint::Bound(shape);
        let end = ArrowEndpoint::Free(Point::new(440.0, 132.0));
        session.execute(Command::AddArrow {
            start,
            end,
            style: Style::default(),
        });
        let id = session.selection().ids()[0];
        let release = press + egui::vec2(20.0, 70.0);
        frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![egui::Event::PointerMoved(press), button(press, true)],
        );
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![egui::Event::PointerMoved(release)],
        );
        assert!(view.arrow_preview().is_some());
        session.execute(Command::Translate {
            ids: vec![shape],
            dx: 10.0,
            dy: 0.0,
        });
        let version = session.doc_version();
        frame(
            &ctx,
            &mut view,
            &mut session,
            Tool::Select,
            vec![button(release, false)],
        );
        assert_eq!(
            arrow_endpoints(&session, id),
            (start, end),
            "press={press:?}"
        );
        assert_eq!(session.doc_version(), version);
        assert!(view.arrow_preview().is_none());
    }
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
    assert!(
        v.arrow_edit
            .as_ref()
            .is_some_and(|edit| edit.draft.preview_endpoints().is_some())
    );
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
    let inside = v.arrow_endpoint_at(&s, 250.0, 132.0);
    assert_eq!(inside, Some(ArrowEndpoint::Bound(shape)));
    let outside = v.arrow_endpoint_at(&s, 262.0, 132.0);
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
            view.arrow_endpoint_at(&source, corner.x, corner.y),
            Some(ArrowEndpoint::Free(corner))
        );
        assert_eq!(
            lineto_engine::arrow_endpoint_at(
                source.doc(),
                corner,
                &HitTolerance::for_zoom(view.zoom),
                view.preferences.snap_radius / view.zoom,
                ArrowEndpointMode::Edit(ElementId(999))
            ),
            Some(ArrowEndpoint::Free(corner))
        );
        let near_edge = Point::new(200.0 + 10.0 / zoom, 100.0);
        assert_eq!(
            view.arrow_endpoint_at(&source, near_edge.x, near_edge.y),
            Some(ArrowEndpoint::Bound(id))
        );
        assert!(
            matches!(lineto_engine::arrow_endpoint_at(source.doc(), near_edge, &HitTolerance::for_zoom(view.zoom), view.preferences.snap_radius / view.zoom, ArrowEndpointMode::Edit(ElementId(999))),
            Some(ArrowEndpoint::Fixed { target, .. }) if target == id)
        );
        view.preferences.snap_radius = 9.0;
        assert_eq!(
            view.arrow_endpoint_at(&source, near_edge.x, near_edge.y),
            Some(ArrowEndpoint::Free(near_edge))
        );
        view.preferences.snap_radius = 0.0;
        let center = Point::new(100.0, 100.0);
        assert_eq!(
            view.arrow_endpoint_at(&source, center.x, center.y),
            Some(ArrowEndpoint::Free(center))
        );
        assert_eq!(
            lineto_engine::arrow_endpoint_at(
                source.doc(),
                center,
                &HitTolerance::for_zoom(view.zoom),
                view.preferences.snap_radius / view.zoom,
                ArrowEndpointMode::Edit(ElementId(999))
            ),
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

fn shape_draft(view: &CanvasView) -> &ShapeDragGesture {
    view.shape_drag
        .as_ref()
        .unwrap_or_else(|| unreachable!("应存在形状拖动草稿"))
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
    assert_eq!(draft.shape_id(), id);
    assert_eq!(
        draft.original_bounds(),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(draft.press(), lineto_geom::Point::new(170.0, 132.0));
    assert_eq!(draft.current(), lineto_geom::Point::new(320.0, 132.0));
    assert_eq!(draft.snap_threshold(), 14.0);
    assert_eq!(
        draft.preview_bounds(),
        Rect::new(250.0, 100.0, 390.0, 164.0)
    );
    assert_eq!(shape_x(&session, id), 100.0, "拖动中正式文档不得修改");
    assert!(session.history().can_redo(), "拖动中已有 Redo 不得被清空");

    let mut out = ctx.run_ui(raw_input(vec![]), |ui| {
        view.draw_elements(ui.painter(), Pos2::ZERO, &session, None);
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
fn shape_drag_release_does_not_commit_after_target_changes() {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let shape = add_shape(&mut session, ShapeKind::Rect, 100.0);
    let start = egui::pos2(170.0, 132.0);
    let end = egui::pos2(320.0, 132.0);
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
    assert!(view.shape_drag.is_some());
    session.execute(Command::SetText {
        id: shape,
        text: "modified while dragging".into(),
    });
    let version = session.doc_version();
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![button(end, false)],
    );
    assert!(view.shape_drag.is_none());
    assert_eq!(
        shape_bounds(&session, shape),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(session.doc_version(), version);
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

/// 真实 Canvas 事件路径下的共享起点回归：同时核对运行时成员、端点解析、
/// 路由起点、Render DisplayItem 起点以及 Canvas 屏幕绘制起点。
fn assert_shared_arrows_coincident(
    view: &CanvasView,
    session: &Session,
    ids: &[ElementId],
    source: ElementId,
    label: &str,
) -> Result<(), String> {
    let elements = session.doc().elements();
    let flags: Vec<(ElementId, bool)> = ids
        .iter()
        .map(|id| (*id, elements.arrow_start_is_shared(*id)))
        .collect();
    let endpoints: Vec<_> = ids
        .iter()
        .map(|id| arrow_endpoints(session, *id).0)
        .collect();
    let point_starts: Vec<Point> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let (start, end) = arrow_endpoints(session, *id);
            elements
                .arrow_points_for(*id, start, end)
                .map(|(point, _)| point)
                .ok_or_else(|| format!("{label}: id={id:?} endpoints={endpoints:?} flags={flags:?} 端点解析失败 index={index}"))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let route_starts: Vec<Point> = ids
        .iter()
        .map(|id| {
            let (start, end) = arrow_endpoints(session, *id);
            elements
                .arrow_route_for(*id, start, end)
                .and_then(|route| route.first().copied())
                .ok_or_else(|| {
                    format!("{label}: id={id:?} endpoints={endpoints:?} flags={flags:?} 无有效路由")
                })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let routes: Vec<Vec<Point>> = ids
        .iter()
        .map(|id| route_of(session, *id).unwrap_or_default())
        .collect();
    let display = lineto_render::build(session.doc(), session.selection().ids());
    let rendered: Vec<(Point, Vec<Point>)> = display
        .items
        .iter()
        .filter_map(|item| match item {
            DisplayItem::Arrow(arrow) => Some((arrow.start, arrow.route.clone())),
            _ => None,
        })
        .collect();
    let render_starts: Vec<Point> = rendered.iter().map(|(start, _)| *start).collect();
    let screen_starts: Vec<(f64, f64)> = render_starts
        .iter()
        .map(|start| view.to_screen(start.x, start.y))
        .collect();
    let diagnostic = format!(
        "{label}: ids={ids:?} endpoints={endpoints:?} flags={flags:?} points={point_starts:?} routes={route_starts:?} renders={render_starts:?} screens={screen_starts:?}"
    );
    assert!(
        flags.iter().all(|(_, shared)| *shared),
        "存在未登记共享成员 {diagnostic}"
    );
    assert!(
        endpoints.iter().all(|endpoint| matches!(
            endpoint,
            ArrowEndpoint::Fixed { target, .. } if *target == source
        )),
        "共享成员起点必须固定指向源形状 {diagnostic}"
    );
    assert_eq!(
        point_starts.len(),
        ids.len(),
        "缺少端点解析结果 {diagnostic}"
    );
    for point in &point_starts {
        assert_eq!(
            *point, point_starts[0],
            "arrow_points_for 起点不一致 {diagnostic}"
        );
    }
    assert_eq!(route_starts.len(), ids.len(), "缺少路由起点 {diagnostic}");
    for point in &route_starts {
        assert_eq!(
            *point, route_starts[0],
            "arrow_route_for 起点不一致 {diagnostic}"
        );
        assert_eq!(*point, point_starts[0], "路由起点偏离端点解析 {diagnostic}");
    }
    assert_eq!(
        render_starts.len(),
        ids.len(),
        "Render DisplayItem 数量异常 {diagnostic}"
    );
    for (index, start) in render_starts.iter().enumerate() {
        assert_eq!(
            *start, route_starts[index],
            "Render 起点偏离路由起点 {diagnostic}"
        );
        assert_eq!(
            rendered[index].1, routes[index],
            "Render 路由偏离 arrow_route_for {diagnostic}"
        );
        assert_eq!(*start, render_starts[0], "Render 起点不一致 {diagnostic}");
    }
    for screen in &screen_starts {
        assert_eq!(
            *screen, screen_starts[0],
            "Canvas 屏幕绘制起点不一致 {diagnostic}"
        );
    }
    for route in &routes {
        assert!(
            route.len() >= 2 && route.iter().all(|p| p.x.is_finite() && p.y.is_finite()),
            "路由必须有效且坐标有限 {diagnostic}"
        );
    }
    assert_rect_outline_point(
        route_starts[0],
        shape_bounds(session, source),
        &format!("共享起点应落在源轮廓 {diagnostic}"),
    );
    Ok(())
}

#[test]
fn gui_shared_start_invariant_survives_move_resize_selection_zoom_and_undo() -> Result<(), String> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 500.0, 450.0, 600.0));
    let left = add_shape_bounds(&mut session, Rect::new(180.0, 150.0, 260.0, 230.0));
    let right = add_shape_bounds(&mut session, Rect::new(540.0, 150.0, 620.0, 230.0));

    let drag = |view: &mut CanvasView,
                session: &mut Session,
                tool: Tool,
                from: egui::Pos2,
                to: egui::Pos2| {
        frame(&ctx, view, session, tool, vec![]);
        frame(
            &ctx,
            view,
            session,
            tool,
            vec![egui::Event::PointerMoved(from), button(from, true)],
        );
        frame(
            &ctx,
            view,
            session,
            tool,
            vec![egui::Event::PointerMoved(to)],
        );
        frame(&ctx, view, session, tool, vec![button(to, false)]);
    };
    let click = |view: &mut CanvasView, session: &mut Session, pos: egui::Pos2| {
        frame(&ctx, view, session, Tool::Select, vec![]);
        frame(
            &ctx,
            view,
            session,
            Tool::Select,
            vec![egui::Event::PointerMoved(pos), button(pos, true)],
        );
        frame(&ctx, view, session, Tool::Select, vec![button(pos, false)]);
    };
    let shape_center = |session: &Session, id: ElementId| {
        let bounds = shape_bounds(session, id);
        let center = bounds.center();
        egui::pos2(center.x as f32, center.y as f32)
    };

    // 真实 Connect 事件连续从同一源形状内部拖出两根箭头。
    let source_center = shape_center(&session, source);
    let left_center = shape_center(&session, left);
    drag(
        &mut view,
        &mut session,
        Tool::Connect,
        source_center,
        left_center,
    );
    let first = session.selection().ids()[0];
    let source_center = shape_center(&session, source);
    let right_center = shape_center(&session, right);
    drag(
        &mut view,
        &mut session,
        Tool::Connect,
        source_center,
        right_center,
    );
    let second = session.selection().ids()[0];
    let ids = [first, second];
    assert_shared_arrows_coincident(&view, &session, &ids, source, "初始创建")?;

    // Document 克隆（Canvas 预览和 History 携带共享成员）必须保留身份。
    let cloned = session.doc().clone();
    for id in ids {
        assert!(
            cloned.elements().arrow_start_is_shared(id),
            "Document 克隆丢失共享身份 id={id:?}"
        );
    }

    // 普通选择拖动源形状，并检查拖动过程中的中间帧。
    let source_center = shape_center(&session, source);
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        source_center,
        egui::pos2(400.0, 70.0),
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "上移源形状")?;

    // 连续移动到右下方。
    let source_center = shape_center(&session, source);
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        source_center,
        egui::pos2(650.0, 420.0),
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "连续移动到右下")?;

    // 用真实右下角手柄缩放源形状（改变宽高比）。
    let before_resize = shape_bounds(&session, source);
    let handle = egui::pos2(before_resize.max_x as f32, before_resize.max_y as f32);
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        handle,
        handle + egui::vec2(100.0, 70.0),
    );
    let after_resize = shape_bounds(&session, source);
    assert!(
        after_resize.width() > before_resize.width()
            && after_resize.height() > before_resize.height(),
        "真实缩放手柄应改变源形状尺寸 before={before_resize:?} after={after_resize:?}"
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "缩放源形状")?;

    // 移动两个目标，改变目标群体相对方向。
    let left_center = shape_center(&session, left);
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        left_center,
        egui::pos2(120.0, 500.0),
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "移动左目标")?;
    let start_after_left = route_of(&session, first).ok_or("移动目标后应有路线")?[0];
    let right_center = shape_center(&session, right);
    drag(
        &mut view,
        &mut session,
        Tool::Select,
        right_center,
        egui::pos2(600.0, 560.0),
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "移动右目标")?;
    let start_after_right = route_of(&session, first).ok_or("移动右目标后应有路线")?[0];
    assert!(
        !point_close_for_test(start_after_right, start_after_left),
        "移动目标后共享起点方向应随目标群体改变 left={start_after_left:?} right={start_after_right:?}"
    );

    // 切换选择对象、选择不同箭头、取消选择。
    let source_center = shape_center(&session, source);
    click(&mut view, &mut session, source_center);
    assert_eq!(session.selection().ids(), &[source], "点击源形状应切换选择");
    assert_shared_arrows_coincident(&view, &session, &ids, source, "选择源形状")?;

    let arrow_click_point =
        |view: &CanvasView, session: &Session, id: ElementId| -> Result<egui::Pos2, &'static str> {
            let route = route_of(session, id).ok_or("箭头应有路线")?;
            let segment = route
                .windows(2)
                .max_by(|a, b| {
                    let da = (a[1].x - a[0].x).hypot(a[1].y - a[0].y);
                    let db = (b[1].x - b[0].x).hypot(b[1].y - b[0].y);
                    da.total_cmp(&db)
                })
                .ok_or("路线至少应包含一段")?;
            let mid = Point::new(
                (segment[0].x + segment[1].x) / 2.0,
                (segment[0].y + segment[1].y) / 2.0,
            );
            let (x, y) = view.to_screen(mid.x, mid.y);
            Ok(egui::pos2(x as f32, y as f32))
        };
    let first_click = arrow_click_point(&view, &session, first)?;
    click(&mut view, &mut session, first_click);
    assert_eq!(
        session.selection().ids(),
        &[first],
        "点击第一根箭头应切换选择"
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "选择第一根箭头")?;
    let second_click = arrow_click_point(&view, &session, second)?;
    click(&mut view, &mut session, second_click);
    assert_eq!(
        session.selection().ids(),
        &[second],
        "点击第二根箭头应切换选择"
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "选择第二根箭头")?;
    click(&mut view, &mut session, egui::pos2(900.0, 650.0));
    assert!(session.selection().ids().is_empty(), "点击空白应取消选择");
    assert_shared_arrows_coincident(&view, &session, &ids, source, "取消选择")?;

    // 真实滚轮缩放画布后起点仍一致。
    let zoom_before = view.zoom;
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![
            egui::Event::PointerMoved(egui::pos2(500.0, 350.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 120.0),
                modifiers: egui::Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            },
        ],
    );
    for _ in 0..30 {
        frame(&ctx, &mut view, &mut session, Tool::Select, vec![]);
    }
    assert!(
        (view.zoom - zoom_before).abs() > 1e-3,
        "滚轮应缩放画布 before={zoom_before} after={}",
        view.zoom
    );
    assert_shared_arrows_coincident(&view, &session, &ids, source, "滚轮缩放画布")?;

    // Undo/Redo 连续操作后共享成员和起点保持一致。
    for step in 0..3 {
        session.undo();
        assert_shared_arrows_coincident(
            &view,
            &session,
            &ids,
            source,
            &format!("Undo 第 {} 步", step + 1),
        )?;
    }
    for step in 0..3 {
        session.redo();
        assert_shared_arrows_coincident(
            &view,
            &session,
            &ids,
            source,
            &format!("Redo 第 {} 步", step + 1),
        )?;
    }
    Ok(())
}

#[test]
fn gui_shared_arrow_start_never_promotes_ordinary_fixed_arrows() -> Result<(), &'static str> {
    let ctx = egui::Context::default();
    let mut view = CanvasView::new();
    let mut session = Session::new();
    let source = add_shape_bounds(&mut session, Rect::new(350.0, 500.0, 450.0, 600.0));
    let left = add_shape_bounds(&mut session, Rect::new(180.0, 150.0, 260.0, 230.0));
    let _right = add_shape_bounds(&mut session, Rect::new(540.0, 150.0, 620.0, 230.0));
    let fixed = ArrowEndpoint::Fixed {
        target: source,
        direction: Point::new(-1.0, 0.0),
    };
    session.execute(Command::AddArrow {
        start: fixed,
        end: ArrowEndpoint::Bound(left),
        style: Style::default(),
    });
    let ordinary = session.selection().ids()[0];
    assert!(
        !session.doc().elements().arrow_start_is_shared(ordinary),
        "普通 Fixed 箭头不应被登记为共享成员"
    );
    let fixed_start = route_of(&session, ordinary).ok_or("普通 Fixed 箭头应有路线")?[0];
    let drag_from =
        |view: &mut CanvasView, session: &mut Session, from: egui::Pos2, to: egui::Pos2| {
            frame(&ctx, view, session, Tool::Connect, vec![]);
            frame(
                &ctx,
                view,
                session,
                Tool::Connect,
                vec![egui::Event::PointerMoved(from), button(from, true)],
            );
            frame(
                &ctx,
                view,
                session,
                Tool::Connect,
                vec![egui::Event::PointerMoved(to)],
            );
            frame(&ctx, view, session, Tool::Connect, vec![button(to, false)]);
        };
    // 从源形状内部拖出第二根箭头：不能把普通 Fixed 箭头并入共享组。
    drag_from(
        &mut view,
        &mut session,
        egui::pos2(400.0, 550.0),
        egui::pos2(580.0, 190.0),
    );
    let second = session.selection().ids()[0];
    assert!(
        !session.doc().elements().arrow_start_is_shared(ordinary),
        "同源回退不得把普通 Fixed 箭头自动登记"
    );
    assert!(
        !session.doc().elements().arrow_start_is_shared(second),
        "仅存在普通 Fixed 时，新箭头不应被登记为共享成员"
    );
    assert_eq!(
        arrow_endpoints(&session, ordinary).0,
        fixed,
        "普通 Fixed 端点不得被改写"
    );
    // 指针贴近普通 Fixed 起点拖出第三根：同样不能登记或改写普通 Fixed。
    let before_second = arrow_endpoints(&session, ordinary);
    drag_from(
        &mut view,
        &mut session,
        egui::pos2(fixed_start.x as f32, fixed_start.y as f32),
        egui::pos2(390.0, 180.0),
    );
    let third = session.selection().ids()[0];
    assert!(
        !session.doc().elements().arrow_start_is_shared(ordinary),
        "近点复用不得把普通 Fixed 箭头自动登记"
    );
    assert!(
        !session.doc().elements().arrow_start_is_shared(third),
        "近点复用普通 Fixed 起点时新箭头不应被登记"
    );
    assert_eq!(
        arrow_endpoints(&session, ordinary),
        before_second,
        "近点复用不得改变普通 Fixed 箭头端点"
    );
    Ok(())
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
fn shape_drag_release_before_pointer_gone_commits_at_release() {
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
    frame(
        &ctx,
        &mut view,
        &mut session,
        Tool::Select,
        vec![
            button(egui::pos2(240.0, 132.0), false),
            egui::Event::PointerGone,
        ],
    );
    assert_eq!(shape_x(&session, id), 170.0);
    session.undo();
    assert_eq!(shape_x(&session, id), 100.0);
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
        view.draw_elements(ui.painter(), Pos2::ZERO, &session, None);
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

#[test]
fn formal_scene_svg_excludes_interaction_layers() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::new();
    let mut view = CanvasView::new();
    let id = add_shape(&mut session, ShapeKind::Diamond, 100.);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(id),
        end: ArrowEndpoint::Free(Point::new(360., 132.)),
        style: Style::default(),
    });
    session.execute(Command::AddText {
        bounds: Rect::new(360., 100., 540., 164.),
        text: "中文 & <SVG>\n第二行".into(),
        text_runs: vec![],
        style: Style::default(),
    });
    let ink = Style {
        stroke: [16, 80, 192, 128],
        stroke_width: 4.,
        ..Style::default()
    };
    let points = vec![
        Point::new(120., 200.),
        Point::new(170., 190.),
        Point::new(230., 210.),
    ];
    session.execute(Command::AddStroke {
        points: points.clone(),
        style: ink.clone(),
    });
    session.selection_mut().set(vec![]);
    let scene = lineto_render::Scene::from_document(session.doc());
    assert_eq!(scene.display().items.len(), 4);
    assert_eq!(scene.display(), &view.screen_display(&session, None).0);
    let svg = scene.svg_sample()?;
    assert!(svg.contains("中文 &amp; &lt;SVG&gt;"));
    assert!(svg.contains("240,132 360,132"));
    assert!(svg.contains("第二行"));
    assert_eq!(svg.matches("<g class=").count(), 4);
    session.selection_mut().set(vec![id]);
    view.style_preview = Some((
        id,
        Style {
            fill: [255, 0, 0, 255],
            ..Style::default()
        },
    ));
    view.ink = PenGesture::begin(&session, points[0], ink.clone()).map(InkGesture::Pen);
    let mut laser = ink;
    laser.brush.kind = BrushKind::Laser;
    view.laser.push_back(LaserTrail {
        points,
        style: laser,
        released_at: 0.,
    });
    let (preview, active) = view.screen_display(&session, None);
    assert!(active);
    assert!(
        matches!(&preview.items[0],DisplayItem::Shape(s) if s.selected && s.style.fill==[255,0,0,255])
    );
    assert_eq!(
        svg,
        lineto_render::Scene::from_document(session.doc()).svg_sample()?
    );
    let path = std::env::temp_dir().join(format!("scene-{}.lto", std::process::id()));
    lineto_io::save(&path, session.doc())?;
    let reopened = lineto_io::open(&path)?;
    std::fs::remove_file(&path)?;
    let restored = lineto_render::Scene::from_document(&reopened);
    assert_eq!(restored.display(), scene.display());
    assert_eq!(restored.svg_sample()?, svg);
    if std::env::var_os("LINETO_WRITE_SVG_SAMPLE").is_some() {
        std::fs::write(std::env::temp_dir().join("architecture-stage5.svg"), svg)?;
    }
    Ok(())
}

#[test]
fn invalid_ink_keeps_redo_and_formal_scene_empty() {
    let mut session = Session::new();
    add_shape(&mut session, ShapeKind::Rect, 100.);
    session.undo();
    let version = session.doc_version();
    let mut laser = Style::default();
    laser.brush.kind = BrushKind::Laser;
    for (points, style) in [
        (vec![], Style::default()),
        (vec![Point::new(f64::NAN, 0.)], Style::default()),
        (vec![Point::new(1., 1.)], laser),
    ] {
        assert!(!commit_gesture(
            &mut session,
            Command::AddStroke { points, style }
        ));
        assert_eq!(session.doc_version(), version);
        assert!(session.history().can_redo());
        assert!(!session.history().can_undo());
        assert!(
            lineto_render::Scene::from_document(session.doc())
                .display()
                .is_empty()
        );
    }
}
