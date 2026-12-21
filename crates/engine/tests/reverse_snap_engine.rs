//! 阶段 3.2-A Engine 反向吸附规划器与复合命令测试。

use lineto_doc::{ArrowEndpoint, ElementId, ElementKind, ShapeKind, Style};
use lineto_engine::{Command, Session};
use lineto_geom::{Point, Rect};

fn add_shape(session: &mut Session, bounds: Rect) -> ElementId {
    let before = session.doc().elements().len();
    session.execute(Command::AddShape {
        kind: ShapeKind::Rect,
        bounds,
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        before + 1,
        "AddShape 应添加"
    );
    session.selection().ids()[0]
}

fn add_arrow(session: &mut Session, start: ArrowEndpoint, end: ArrowEndpoint) -> ElementId {
    let before = session.doc().elements().len();
    session.execute(Command::AddArrow {
        start,
        end,
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        before + 1,
        "AddArrow 应添加"
    );
    session.selection().ids()[0]
}

fn shape_bounds(session: &Session, id: ElementId) -> Rect {
    let element = session.doc().elements().get(id).expect("形状应存在");
    match &element.kind {
        ElementKind::Shape { bounds, .. } => *bounds,
        _ => panic!("{id:?} 不是形状"),
    }
}

fn endpoints(session: &Session, arrow: ElementId) -> (ArrowEndpoint, ArrowEndpoint) {
    let element = session.doc().elements().get(arrow).expect("箭头应存在");
    match &element.kind {
        ElementKind::Arrow { start, end, .. } => (*start, *end),
        _ => panic!("{arrow:?} 不是箭头"),
    }
}

fn move_and_snap(session: &mut Session, shape: ElementId, dx: f64, dy: f64, threshold: f64) {
    session.execute(Command::TranslateShapeAndSnap {
        shape_id: shape,
        dx,
        dy,
        snap_threshold: threshold,
    });
}

#[test]
fn single_arrow_endpoint_binds_with_shape_move_and_one_step_undo_redo() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, Rect::new(500.0, 100.0, 640.0, 164.0));
    let p0 = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p0),
    );

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    let moved = Rect::new(100.0, 100.0, 240.0, 164.0);
    assert_eq!(shape_bounds(&session, a), moved);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
    assert!(!session.history().can_redo());

    session.undo();
    assert_eq!(shape_bounds(&session, a), Rect::new(0.0, 0.0, 140.0, 64.0));
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(p0))
    );
    assert!(session.history().can_redo());

    session.redo();
    assert_eq!(shape_bounds(&session, a), moved);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
}

#[test]
fn multiple_arrows_bind_to_same_moved_shape_in_one_step() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, Rect::new(500.0, 100.0, 640.0, 164.0));
    let right = Point::new(245.0, 132.0);
    let top = Point::new(170.0, 95.0);
    let arrow1 = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(right),
    );
    let arrow2 = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(top),
    );

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    assert_eq!(
        endpoints(&session, arrow1),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
    assert_eq!(
        endpoints(&session, arrow2),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
    session.undo();
    assert_eq!(
        endpoints(&session, arrow1),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(right))
    );
    assert_eq!(
        endpoints(&session, arrow2),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(top))
    );
    assert_eq!(shape_bounds(&session, a), Rect::new(0.0, 0.0, 140.0, 64.0));
    session.redo();
    assert_eq!(
        endpoints(&session, arrow1),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
    assert_eq!(
        endpoints(&session, arrow2),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a))
    );
}

#[test]
fn bound_endpoints_are_never_preempted() {
    let mut session = Session::new();
    let c = add_shape(&mut session, Rect::new(100.0, 100.0, 240.0, 164.0));
    let d = add_shape(&mut session, Rect::new(500.0, 100.0, 640.0, 164.0));
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(c),
        ArrowEndpoint::Bound(d),
    );

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(c), ArrowEndpoint::Bound(d))
    );
}

#[test]
fn internal_candidate_wins_over_external_and_topmost_internal_wins() {
    let p = Point::new(170.0, 132.0);
    let b_bounds = Rect::new(500.0, 100.0, 640.0, 164.0);
    let s_bounds = Rect::new(172.0, 100.0, 300.0, 164.0);

    // A 在最上层且 p 在 A 内部；S 为更近的静止外部候选，内部 A 必须优先。
    let mut session = Session::new();
    let s = add_shape(&mut session, s_bounds);
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "内部候选 A 应优先于外部候选，且忽略静止候选 S（{s:?}）"
    );

    // A 在最底层，S1、S2 依次覆盖在 A 上方且都包含 p；最上层 S2 胜出，不绑定 A。
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _s1 = add_shape(&mut session, Rect::new(100.0, 100.0, 260.0, 164.0));
    let _s2 = add_shape(&mut session, Rect::new(90.0, 90.0, 280.0, 170.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(p)),
        "多个内部候选时最上层 S2 胜出，不应绑定 A"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn boundary_candidate_is_internal_and_wins_over_external() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _s = add_shape(&mut session, Rect::new(242.0, 100.0, 300.0, 164.0));
    let b = add_shape(&mut session, Rect::new(500.0, 100.0, 640.0, 164.0));
    let boundary_point = Point::new(240.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(boundary_point),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "落在轮廓边界上的候选属于内部候选，应优先于外部静止候选"
    );
}

#[test]
fn external_candidate_uses_nearest_outline_distance_and_tie_uses_draw_order() {
    let p = Point::new(245.0, 132.0);
    let b_bounds = Rect::new(600.0, 100.0, 740.0, 164.0);

    // 移动后的 A 距离 5；静止 S 距离 3，更近 → S 胜出，不绑定 A。
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _near = add_shape(&mut session, Rect::new(248.0, 100.0, 388.0, 164.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(p)),
        "更近的外部静止候选应胜出，不应绑定 A"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );

    // 移动后的 A 距离 5；静止 S 距离 10，均在该阈值内 → A 最近，绑定 A。
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _far = add_shape(&mut session, Rect::new(255.0, 100.0, 395.0, 164.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "A 轮廓更近时应绑定 A"
    );

    // 外部距离相等：A 在底层、S 在上层 → S 胜出；A 在上层 → A 胜出。
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _top_s = add_shape(&mut session, Rect::new(250.0, 100.0, 390.0, 164.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(p)),
        "等距时上层 S 胜出，不应绑定底层 A"
    );

    let mut session = Session::new();
    let _bottom_s = add_shape(&mut session, Rect::new(250.0, 100.0, 390.0, 164.0));
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, b_bounds);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "等距时上层 A 应胜出"
    );
}

#[test]
fn outside_snap_threshold_does_not_bind() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, Rect::new(600.0, 100.0, 740.0, 164.0));
    let p = Point::new(255.0, 132.0); // 距最终 A 右边界 15
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Free(p))
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn both_free_endpoints_hitting_same_target_bind_neither() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let left = Point::new(95.0, 132.0);
    let right = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Free(left),
        ArrowEndpoint::Free(right),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Free(left), ArrowEndpoint::Free(right)),
        "同一箭头两端都命中目标时两端都不绑定"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn free_endpoint_does_not_bind_when_other_endpoint_already_bound_to_target() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let p = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(a),
        ArrowEndpoint::Free(p),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(a), ArrowEndpoint::Free(p)),
        "另一端已绑定目标形状时，自由端不能再绑定同一目标"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn invalid_shape_geometries_are_not_candidates() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _zero_width = add_shape(&mut session, Rect::new(245.0, 132.0, 245.0, 200.0));
    let _zero_height = add_shape(&mut session, Rect::new(245.0, 132.0, 320.0, 132.0));
    let _negative = add_shape(&mut session, Rect::new(300.0, 180.0, 250.0, 120.0));
    let _nan = add_shape(&mut session, Rect::new(f64::NAN, 100.0, 400.0, 164.0));
    let b = add_shape(&mut session, Rect::new(600.0, 100.0, 740.0, 164.0));
    let p = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(p),
    );

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a)),
        "无效几何候选必须被排除，合法移动形状 A 应胜出"
    );
}

#[test]
fn candidate_validation_failure_skips_binding_but_keeps_shape_move() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let _b = add_shape(&mut session, Rect::new(10.0, 100.0, 150.0, 164.0));
    let p0 = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Free(p0),
        ArrowEndpoint::Bound(_b),
    );
    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);
    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Free(p0), ArrowEndpoint::Bound(_b)),
        "候选绑定校验失败（方向/合法箭头）时不得写入绑定"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn midpoint_fallback_is_never_accepted_as_valid_binding() {
    let mut session = Session::new();
    // S 与 A 最终几何完全一致；A 后添加因此在上层。自由端点命中 A 时，
    // 若绑定会与 Bound(S) 形成同几何两端，arrow_points 回退中点且 valid_arrow 拒绝。
    let s = add_shape(&mut session, Rect::new(100.0, 100.0, 240.0, 164.0));
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let p = Point::new(245.0, 132.0);
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(s),
        ArrowEndpoint::Free(p),
    );

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    assert_eq!(
        endpoints(&session, arrow),
        (ArrowEndpoint::Bound(s), ArrowEndpoint::Free(p)),
        "中点回退不能被当作有效绑定结果写入"
    );
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
}

#[test]
fn invalid_target_is_rejected_before_it_can_block_shape_movement() {
    let mut session = Session::new();
    let invalid_shape = add_shape(&mut session, Rect::new(10.0, 10.0, 10.0, 40.0));
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let p = Point::new(245.0, 132.0);
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(invalid_shape),
        end: ArrowEndpoint::Free(p),
        style: Style::default(),
    });
    assert_eq!(session.doc().elements().len(), 2);

    move_and_snap(&mut session, a, 100.0, 100.0, 14.0);

    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(100.0, 100.0, 240.0, 164.0)
    );
    assert_eq!(session.doc().elements().len(), 2);
}

#[test]
fn invalid_parameters_no_change_and_preserve_redo() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    let b = add_shape(&mut session, Rect::new(500.0, 100.0, 640.0, 164.0));
    let arrow = add_arrow(
        &mut session,
        ArrowEndpoint::Bound(b),
        ArrowEndpoint::Free(Point::new(245.0, 132.0)),
    );
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 10.0,
        dy: 0.0,
    });
    session.undo();
    assert!(session.history().can_redo());
    let before_bounds = shape_bounds(&session, a);
    let before_arrow = endpoints(&session, arrow);

    for (shape, dx, dy, threshold) in [
        (a, f64::NAN, 0.0, 14.0),
        (a, 0.0, f64::INFINITY, 14.0),
        (a, 100.0, 100.0, f64::NAN),
        (a, 100.0, 100.0, -1.0),
        (ElementId(9999), 100.0, 100.0, 14.0),
        (arrow, 100.0, 100.0, 14.0),
        (a, 0.0, 0.0, 14.0),
    ] {
        move_and_snap(&mut session, shape, dx, dy, threshold);
        assert_eq!(shape_bounds(&session, a), before_bounds);
        assert_eq!(endpoints(&session, arrow), before_arrow);
        assert!(session.history().can_redo(), "无效命令不得清空 redo");
    }
}

#[test]
fn invalid_final_bounds_no_change_and_no_history_entry() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(1.0e307, 0.0, 1.1e307, 64.0));
    move_and_snap(&mut session, a, 1.7e308, 0.0, 14.0);
    assert_eq!(
        shape_bounds(&session, a),
        Rect::new(1.0e307, 0.0, 1.1e307, 64.0)
    );
    // 若无效命令错误记录历史，这一次 undo 不会清空文档。
    session.undo();
    assert!(session.doc().is_empty(), "无效命令不应产生 History 记录");
}

#[test]
fn legacy_translate_grouping_behavior_is_unchanged() {
    let mut session = Session::new();
    let a = add_shape(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
    session.begin_translation(a);
    for _ in 0..5 {
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 1.0,
            dy: 0.0,
        });
    }
    session.end_translation();
    assert_eq!(shape_bounds(&session, a).min_x, 5.0);
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 2.0,
        dy: 0.0,
    });
    assert_eq!(shape_bounds(&session, a).min_x, 7.0);
    session.undo();
    assert_eq!(shape_bounds(&session, a).min_x, 5.0);
    session.undo();
    assert_eq!(shape_bounds(&session, a).min_x, 0.0);
}
