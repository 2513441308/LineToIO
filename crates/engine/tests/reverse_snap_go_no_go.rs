//! 阶段 3.2 Go/No-Go 前置验证：现有箭头解析与校验是否足以支撑反向吸附。
//! 仅验证公开行为，不修改生产代码。

use lineto_doc::{
    ArrowEndpoint, ElementId, ElementKind, ShapeKind, Style, boundary_point, outline_proximity,
};
use lineto_engine::{Command, Session};
use lineto_geom::{Point, Rect};

fn all_shape_kinds() -> [ShapeKind; 6] {
    [
        ShapeKind::Rect,
        ShapeKind::RoundedRect,
        ShapeKind::Terminator,
        ShapeKind::Circle,
        ShapeKind::Ellipse,
        ShapeKind::Diamond,
    ]
}

fn add_shape(session: &mut Session, kind: ShapeKind, bounds: Rect, radius: f32) -> ElementId {
    let before = session.doc().elements().len();
    session.execute(Command::AddShape {
        kind,
        bounds,
        style: Style {
            corner_radius: radius,
            ..Style::default()
        },
    });
    assert_eq!(
        session.doc().elements().len(),
        before + 1,
        "{kind:?}: AddShape 应添加元素"
    );
    session.selection().ids()[0]
}

fn shape_geometry(session: &Session, id: ElementId) -> (ShapeKind, Rect, f64) {
    let element = session.doc().elements().get(id).expect("形状应存在");
    let ElementKind::Shape { kind, bounds, .. } = &element.kind else {
        panic!("目标 {id:?} 不是形状");
    };
    (*kind, *bounds, f64::from(element.style.corner_radius))
}

fn assert_bound_endpoint_on_outline(session: &Session, id: ElementId, point: Point, label: &str) {
    let (kind, bounds, radius) = shape_geometry(session, id);
    let some = outline_proximity(kind, bounds, radius, point);
    let proximity = some.unwrap_or_else(|| panic!("{label}: 轮廓查询应返回 Some"));
    assert!(
        proximity.inside,
        "{label}: 绑定端点 {point:?} 不在形状 {kind:?} 轮廓/内部，proximity={proximity:?}"
    );
    assert_eq!(
        proximity.distance, 0.0,
        "{label}: 绑定端点应位于轮廓上（inside 且 distance=0），proximity={proximity:?}"
    );
}

fn assert_valid_bound_arrow(
    session: &Session,
    start: ArrowEndpoint,
    end: ArrowEndpoint,
    label: &str,
) -> (Point, Point) {
    let elements = session.doc().elements();
    assert!(
        elements.valid_arrow(start, end),
        "{label}: valid_arrow 应为 true"
    );
    let (p, q) = elements
        .arrow_points(start, end)
        .unwrap_or_else(|| panic!("{label}: arrow_points 应返回 Some"));
    assert!(
        [p.x, p.y, q.x, q.y].into_iter().all(f64::is_finite),
        "{label}: 解析坐标应有限，实际 {p:?} {q:?}"
    );
    let length = (p.x - q.x).hypot(p.y - q.y);
    assert!(
        length > 1e-6,
        "{label}: 两端不应重合或退化，实际长度 {length}，端点 {p:?} {q:?}"
    );
    if let ArrowEndpoint::Bound(id) = start {
        assert_bound_endpoint_on_outline(session, id, p, label);
    }
    if let ArrowEndpoint::Bound(id) = end {
        assert_bound_endpoint_on_outline(session, id, q, label);
    }
    (p, q)
}

fn assert_reverse_binding(
    session: &Session,
    target: ElementId,
    other: ElementId,
    free_point: Point,
    label: &str,
) {
    let start = ArrowEndpoint::Bound(other);
    let free_end = ArrowEndpoint::Free(free_point);
    let elements = session.doc().elements();
    let (q_before, p0) = elements
        .arrow_points(start, free_end)
        .unwrap_or_else(|| panic!("{label}: 绑定前 arrow_points 应返回 Some"));
    assert_eq!(p0, free_point, "{label}: 自由端解析应保持原坐标");
    assert!(
        elements.valid_arrow(start, free_end),
        "{label}: 绑定前箭头应合法"
    );

    let bound_end = ArrowEndpoint::Bound(target);
    let (other_after, p1) = assert_valid_bound_arrow(session, start, bound_end, label);
    assert!(
        [other_after.x, other_after.y]
            .into_iter()
            .all(f64::is_finite),
        "{label}: 另一端解析坐标应有限"
    );

    for (when, q) in [("绑定前", q_before), ("绑定后", other_after)] {
        let v0x = p0.x - q.x;
        let v0y = p0.y - q.y;
        let v1x = p1.x - q.x;
        let v1y = p1.y - q.y;
        let len0 = v0x.hypot(v0y);
        let len1 = v1x.hypot(v1y);
        assert!(
            len0 > 1e-6 && len1 > 1e-6,
            "{label}: {when}方向向量不能退化，len0={len0} len1={len1}"
        );
        let dot = (v0x * v1x + v0y * v1y) / (len0 * len1);
        assert!(
            dot > 0.0,
            "{label}: {when}相对另一端点方向反转，dot={dot}，p0={p0:?} p1={p1:?} q={q:?}"
        );
    }
}

/// 每种形状的常规连接、近边界、不同长宽比、圆角半径、平移重解析与反向绑定。
fn check_regular_connections(kind: ShapeKind) {
    let a_bounds = Rect::new(100.0, 100.0, 240.0, 164.0);
    let b_bounds = Rect::new(500.0, 100.0, 640.0, 164.0);
    let vertical_bounds = Rect::new(100.0, 320.0, 240.0, 384.0);
    let diagonal_bounds = Rect::new(500.0, 420.0, 640.0, 484.0);
    let mut session = Session::new();
    let a = add_shape(&mut session, kind, a_bounds, 16.0);
    let b = add_shape(&mut session, kind, b_bounds, 16.0);
    let c = add_shape(&mut session, kind, vertical_bounds, 16.0);
    let d = add_shape(&mut session, kind, diagonal_bounds, 16.0);

    // 水平、垂直、斜向，正反两个方向。
    for (start, end, label) in [
        (ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(b), "水平 A→B"),
        (ArrowEndpoint::Bound(b), ArrowEndpoint::Bound(a), "水平 B→A"),
        (ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(c), "垂直 A→C"),
        (ArrowEndpoint::Bound(c), ArrowEndpoint::Bound(a), "垂直 C→A"),
        (ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(d), "斜向 A→D"),
        (ArrowEndpoint::Bound(d), ArrowEndpoint::Bound(a), "斜向 D→A"),
    ] {
        assert_valid_bound_arrow(&session, start, end, &format!("{kind:?} {label}"));
    }

    // 反向吸附：自由端点位于目标轮廓外侧与内侧近边界。
    let toward_b = b_bounds.center();
    let edge = boundary_point(kind, a_bounds, 16.0, toward_b);
    assert_reverse_binding(
        &session,
        a,
        b,
        Point::new(edge.x + 5.0, edge.y),
        &format!("{kind:?} 近边界外侧反向绑定"),
    );
    assert_reverse_binding(
        &session,
        a,
        b,
        Point::new(edge.x - 5.0, edge.y),
        &format!("{kind:?} 近边界内侧反向绑定"),
    );

    // 斜向自由端点靠近轮廓边界。
    let toward_d = diagonal_bounds.center();
    let diag_edge = boundary_point(kind, a_bounds, 16.0, toward_d);
    let ux = (toward_d.x - a_bounds.center().x)
        / (toward_d.x - a_bounds.center().x).hypot(toward_d.y - a_bounds.center().y);
    let uy = (toward_d.y - a_bounds.center().y)
        / (toward_d.x - a_bounds.center().x).hypot(toward_d.y - a_bounds.center().y);
    assert_reverse_binding(
        &session,
        a,
        d,
        Point::new(diag_edge.x + ux * 5.0, diag_edge.y + uy * 5.0),
        &format!("{kind:?} 斜向近边界反向绑定"),
    );

    // 目标形状平移后重新解析。
    let start = ArrowEndpoint::Bound(a);
    let end = ArrowEndpoint::Bound(b);
    let (before_p, before_q) = assert_valid_bound_arrow(&session, start, end, "平移前");
    session.execute(Command::Translate {
        ids: vec![a],
        dx: 30.0,
        dy: 15.0,
    });
    let (after_p, after_q) = assert_valid_bound_arrow(&session, start, end, "平移后");
    assert_ne!(after_p, before_p, "{kind:?}: 平移后绑定端应随轮廓重新解析");
    assert_ne!(
        after_q, before_q,
        "{kind:?}: 另一端径向方向变化后应重新解析"
    );

    // 不同长宽比：宽形与高形。
    let wide = Rect::new(100.0, 100.0, 340.0, 160.0);
    let tall = Rect::new(100.0, 100.0, 160.0, 340.0);
    let partner = Rect::new(500.0, 100.0, 640.0, 164.0);
    let wide_id = add_shape(&mut session, kind, wide, 16.0);
    let tall_id = add_shape(&mut session, kind, tall, 16.0);
    let partner_id = add_shape(&mut session, kind, partner, 16.0);
    for (id, label) in [(wide_id, "宽形"), (tall_id, "高形")] {
        assert_valid_bound_arrow(
            &session,
            ArrowEndpoint::Bound(id),
            ArrowEndpoint::Bound(partner_id),
            &format!("{kind:?} {label}水平正向"),
        );
        assert_valid_bound_arrow(
            &session,
            ArrowEndpoint::Bound(partner_id),
            ArrowEndpoint::Bound(id),
            &format!("{kind:?} {label}水平反向"),
        );
    }
}

/// 圆角半径 0、中间值、最大有效值（RoundedRect 语义；Terminator 使用固定短半轴）。
fn check_corner_radius_variants(kind: ShapeKind, radii: [f32; 3]) {
    let mut session = Session::new();
    let a_bounds = Rect::new(100.0, 100.0, 240.0, 164.0);
    let b_bounds = Rect::new(500.0, 100.0, 640.0, 164.0);
    let mut ids: Vec<(ElementId, ElementId, f32)> = Vec::new();
    for radius in radii {
        let a = add_shape(&mut session, kind, a_bounds, radius);
        let b = add_shape(&mut session, kind, b_bounds, radius);
        ids.push((a, b, radius));
    }
    for (a, b, radius) in ids {
        assert_valid_bound_arrow(
            &session,
            ArrowEndpoint::Bound(a),
            ArrowEndpoint::Bound(b),
            &format!("{kind:?} radius={radius} A→B"),
        );
        assert_valid_bound_arrow(
            &session,
            ArrowEndpoint::Bound(b),
            ArrowEndpoint::Bound(a),
            &format!("{kind:?} radius={radius} B→A"),
        );
        let edge = boundary_point(kind, a_bounds, f64::from(radius), b_bounds.center());
        assert_reverse_binding(
            &session,
            a,
            b,
            Point::new(edge.x + 5.0, edge.y),
            &format!("{kind:?} radius={radius} 近边界反向绑定"),
        );
    }
}

#[test]
fn rect_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::Rect);
    check_corner_radius_variants(ShapeKind::Rect, [0.0, 8.0, 32.0]);
}

#[test]
fn rounded_rect_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::RoundedRect);
    check_corner_radius_variants(ShapeKind::RoundedRect, [0.0, 16.0, 32.0]);
}

#[test]
fn terminator_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::Terminator);
    check_corner_radius_variants(ShapeKind::Terminator, [0.0, 16.0, 32.0]);
}

#[test]
fn circle_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::Circle);
}

#[test]
fn ellipse_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::Ellipse);
}

#[test]
fn diamond_regular_connections_are_valid() {
    check_regular_connections(ShapeKind::Diamond);
}

#[test]
fn degenerate_free_endpoints_and_short_lengths_are_rejected() {
    let mut session = Session::new();
    let _shape = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(100.0, 100.0, 240.0, 164.0),
        8.0,
    );
    let elements = session.doc().elements();
    let p = Point::new(50.0, 50.0);
    let (a, b) = elements
        .arrow_points(ArrowEndpoint::Free(p), ArrowEndpoint::Free(p))
        .expect("重合自由端当前返回 Some 回退值");
    assert_eq!(a, b, "重合自由端应回退为同一中点");
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Free(p), ArrowEndpoint::Free(p)),
        "重合自由端必须被 valid_arrow 拒绝"
    );

    let tiny = Point::new(50.0 + 5e-7, 50.0);
    let pair = elements
        .arrow_points(ArrowEndpoint::Free(p), ArrowEndpoint::Free(tiny))
        .expect("极短自由箭头返回 Some");
    assert_ne!(pair.0, pair.1, "5e-7 长度不触发中点回退");
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Free(p), ArrowEndpoint::Free(tiny)),
        "小于 1e-6 的极短箭头必须拒绝"
    );

    let ultra_tiny = Point::new(50.0 + 1e-10, 50.0);
    let pair = elements
        .arrow_points(ArrowEndpoint::Free(p), ArrowEndpoint::Free(ultra_tiny))
        .expect("极短自由箭头返回 Some 回退值");
    assert_eq!(pair.0, pair.1, "1e-10 长度应回退为同一中点");
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Free(p), ArrowEndpoint::Free(ultra_tiny)),
        "1e-10 极短箭头必须拒绝"
    );

    let count = session.doc().elements().len();
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Free(p),
        end: ArrowEndpoint::Free(p),
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        count,
        "AddArrow 不应写入退化箭头"
    );
}

#[test]
fn degenerate_same_shape_binding_is_rejected() {
    let mut session = Session::new();
    let a = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(100.0, 100.0, 240.0, 164.0),
        8.0,
    );
    let elements = session.doc().elements();
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(a)),
        "两端绑定同一形状必须被 valid_arrow 拒绝"
    );
    let count = session.doc().elements().len();
    session.execute(Command::Connect {
        from: a,
        to: a,
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        count,
        "Connect 自连接不应新增箭头"
    );
    session.execute(Command::AddArrow {
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(a),
        style: Style::default(),
    });
    assert_eq!(
        session.doc().elements().len(),
        count,
        "AddArrow 两端同绑定不应新增箭头"
    );

    let b = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(500.0, 100.0, 640.0, 164.0),
        8.0,
    );
    session.execute(Command::Connect {
        from: a,
        to: b,
        style: Style::default(),
    });
    let arrow = session
        .doc()
        .elements()
        .iter()
        .find(|e| e.is_arrow())
        .expect("应创建合法箭头")
        .id;
    let original = session.doc().elements().get(arrow).map(|e| e.kind.clone());
    session.execute(Command::SetArrowEndpoints {
        id: arrow,
        start: ArrowEndpoint::Bound(a),
        end: ArrowEndpoint::Bound(a),
    });
    assert_eq!(
        session.doc().elements().get(arrow).map(|e| e.kind.clone()),
        original,
        "SetArrowEndpoints 不得写入两端同绑定"
    );
}

#[test]
fn degenerate_direction_and_overlap_fallbacks_are_rejected() {
    let mut session = Session::new();
    // 重叠几何：与 doc 现有回归用例相同的重叠布局。
    let a = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(100.0, 100.0, 244.0, 204.0),
        8.0,
    );
    let b = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(102.0, 140.0, 242.0, 260.0),
        8.0,
    );
    let elements = session.doc().elements();
    let pair = elements
        .arrow_points(ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(b))
        .expect("重叠形状当前返回 Some 回退值");
    assert_eq!(pair.0, pair.1, "方向退化/重叠时应回退为同一中点");
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(b)),
        "退化中点不能通过 valid_arrow"
    );

    let c = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(300.0, 100.0, 440.0, 164.0),
        8.0,
    );
    let d = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(300.0, 100.0, 440.0, 164.0),
        8.0,
    );
    let elements = session.doc().elements();
    let pair = elements
        .arrow_points(ArrowEndpoint::Bound(c), ArrowEndpoint::Bound(d))
        .expect("完全重合形状当前返回 Some 回退值");
    assert_eq!(pair.0, pair.1);
    assert!(
        !elements.valid_arrow(ArrowEndpoint::Bound(c), ArrowEndpoint::Bound(d)),
        "完全同几何形状绑定必须被 valid_arrow 拒绝"
    );
}

#[test]
fn invalid_target_geometry_is_excluded_by_outline_but_not_valid_arrow_alone() {
    for kind in all_shape_kinds() {
        let mut session = Session::new();
        let invalid = add_shape(&mut session, kind, Rect::new(10.0, 10.0, 10.0, 40.0), 8.0);
        let (_, bounds, radius) = shape_geometry(&session, invalid);
        assert!(
            outline_proximity(kind, bounds, radius, Point::new(100.0, 100.0)).is_none(),
            "{kind:?}: 零宽高形状必须被 outline_proximity 拒绝"
        );
        let elements = session.doc().elements();
        let endpoint = ArrowEndpoint::Bound(invalid);
        let free = ArrowEndpoint::Free(Point::new(100.0, 100.0));
        // 记录现有实现行为：boundary_point 对无效尺寸回退中心，arrow_points
        // 仍可能返回有限点，valid_arrow 本身不检查目标几何有效性。
        let pair = elements
            .arrow_points(endpoint, free)
            .expect("无效尺寸形状当前仍由 boundary_point 回退中心");
        assert!(
            [pair.0.x, pair.0.y, pair.1.x, pair.1.y]
                .into_iter()
                .all(f64::is_finite),
            "{kind:?}: 现有回退返回有限坐标"
        );
        assert_eq!(pair.0, bounds.center(), "{kind:?}: 回退点为中心");
        assert!(
            elements.valid_arrow(endpoint, free),
            "{kind:?}: 现有 valid_arrow 单独不拒绝无效目标几何（需规划器用 outline_proximity 过滤）"
        );
    }

    // 非有限 bounds：boundary_point 回退 ORIGIN，同样需要规划器前置过滤。
    let mut session = Session::new();
    let nan_shape = add_shape(
        &mut session,
        ShapeKind::Rect,
        Rect::new(f64::NAN, 0.0, 10.0, 10.0),
        8.0,
    );
    let (_, bounds, radius) = shape_geometry(&session, nan_shape);
    assert!(
        outline_proximity(ShapeKind::Rect, bounds, radius, Point::new(100.0, 100.0)).is_none(),
        "非有限 bounds 必须被 outline_proximity 拒绝"
    );
    let elements = session.doc().elements();
    let endpoint = ArrowEndpoint::Bound(nan_shape);
    let free = ArrowEndpoint::Free(Point::new(100.0, 100.0));
    assert_eq!(
        boundary_point(ShapeKind::Rect, bounds, radius, Point::new(100.0, 100.0)),
        Point::new(0.0, 0.0),
        "非有限 bounds 时 boundary_point 直接调用回退 ORIGIN"
    );
    assert!(
        elements.arrow_points(endpoint, free).is_none(),
        "非有限 bounds 时 endpoint_position/arrow_points 因中心非有限返回 None"
    );
    assert!(
        !elements.valid_arrow(endpoint, free),
        "非有限 bounds 必须被 valid_arrow 拒绝"
    );
}
