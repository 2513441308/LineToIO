//! 图形拖动反向吸附的纯规划与最终状态校验。
//!
//! 只处理 `Free` 端点；候选几何距离统一由 `lineto_doc::outline_proximity` 提供。
//! 规划阶段不修改正式文档，所有修改都先在临时文档中验证。

use lineto_doc::{
    ArrowEndpoint, Document, ElementId, ElementKind, OutlineProximity, ShapeKind, boundary_point,
    outline_proximity,
};
use lineto_geom::{Point, Rect};

/// 箭头端点位于起点还是终点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EndpointSide {
    Start,
    End,
}

/// 一个待执行的自由端点绑定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SnapBinding {
    pub arrow_id: ElementId,
    pub side: EndpointSide,
    pub target_shape_id: ElementId,
    pub distance: f64,
    pub inside: bool,
}

/// 一次反向吸附的完整计划。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReverseSnapPlan {
    pub bindings: Vec<SnapBinding>,
    pub changed: bool,
}

impl ReverseSnapPlan {
    pub(crate) fn affected_arrows(&self) -> Vec<ElementId> {
        let mut ids = Vec::new();
        for binding in &self.bindings {
            if !ids.contains(&binding.arrow_id) {
                ids.push(binding.arrow_id);
            }
        }
        ids
    }
}

const MIN_ARROW_LENGTH: f64 = 1e-6;

#[derive(Clone, Copy)]
struct ShapeCandidate {
    id: ElementId,
    order: usize,
    kind: ShapeKind,
    bounds: Rect,
    corner_radius: f64,
}

#[derive(Clone, Copy)]
struct CandidateOutcome {
    id: ElementId,
    inside: bool,
    distance: f64,
}

/// 查找指针附近的形状，与移动形状时的反向吸附使用同一套候选排序。
pub fn snap_shape_at(doc: &Document, point: Point, threshold: f64) -> Option<ElementId> {
    best_candidate(shape_candidates(doc), point, threshold).map(|hit| hit.id)
}

fn shape_candidates(doc: &Document) -> impl Iterator<Item = ShapeCandidate> + '_ {
    doc.elements()
        .visible_in_draw_order()
        .enumerate()
        .filter_map(|(order, element)| shape_candidate(order, element))
}

fn shape_candidate(order: usize, element: &lineto_doc::Element) -> Option<ShapeCandidate> {
    let ElementKind::Shape { kind, bounds, .. } = element.kind else {
        return None;
    };
    Some(ShapeCandidate {
        id: element.id,
        order,
        kind,
        bounds,
        corner_radius: f64::from(element.style.corner_radius),
    })
}

pub(crate) fn snap_in_candidates<'a>(
    candidates: impl IntoIterator<Item = (usize, &'a lineto_doc::Element)>,
    point: Point,
    threshold: f64,
) -> Option<ElementId> {
    best_candidate(
        candidates
            .into_iter()
            .filter_map(|(slot, e)| shape_candidate(slot, e)),
        point,
        threshold,
    )
    .map(|hit| hit.id)
}

/// 根据移动后的最终矩形规划反向吸附。返回 `None` 表示参数或移动目标无效。
pub(crate) fn plan_reverse_snap(
    doc: &Document,
    moved_shape: ElementId,
    final_bounds: Rect,
    snap_threshold: f64,
) -> Option<ReverseSnapPlan> {
    if !snap_threshold.is_finite() || snap_threshold < 0.0 || !bounds_valid(final_bounds) {
        return None;
    }
    let moved = doc.elements().get(moved_shape)?;
    if !moved.is_shape() || doc.elements().is_locked(moved.id) {
        return None;
    }

    // 临时文档先应用移动后的目标几何，供候选搜索和所有假设性绑定验证使用。
    let mut trial_doc = doc.clone();
    let moved_element = trial_doc.elements_mut().get_mut(moved_shape)?;
    if let ElementKind::Shape { bounds, .. } = &mut moved_element.kind {
        *bounds = final_bounds;
    } else {
        return None;
    }

    let shapes: Vec<_> = shape_candidates(&trial_doc).collect();

    let arrows: Vec<(ElementId, ArrowEndpoint, ArrowEndpoint)> = doc
        .elements()
        .visible_in_draw_order()
        .filter(|element| !doc.elements().is_locked(element.id))
        .filter_map(|element| match &element.kind {
            ElementKind::Arrow { start, end, .. } => Some((element.id, *start, *end)),
            _ => None,
        })
        .collect();

    let mut bindings = Vec::new();
    for (arrow_id, start, end) in arrows {
        let start_hit = free_endpoint_hits_moved(&shapes, start, moved_shape, snap_threshold);
        let end_hit = free_endpoint_hits_moved(&shapes, end, moved_shape, snap_threshold);
        let start_bound_moved = start.binding() == Some(moved_shape);
        let end_bound_moved = end.binding() == Some(moved_shape);

        // 同一箭头两端同时命中目标、或另一端已绑定目标时，不产生任何新绑定。
        let plan_start = start_hit.is_some() && end_hit.is_none() && !end_bound_moved;
        let plan_end = end_hit.is_some() && start_hit.is_none() && !start_bound_moved;

        if plan_start
            && let Some(outcome) = start_hit
            && let ArrowEndpoint::Free(free_point) = start
            && validate_candidate_binding(
                &trial_doc,
                arrow_id,
                EndpointSide::Start,
                free_point,
                moved_shape,
            )
            .is_some()
        {
            let Some(candidate_doc) =
                bind_endpoint_clone(&trial_doc, arrow_id, EndpointSide::Start, moved_shape)
            else {
                continue;
            };
            trial_doc = candidate_doc;
            bindings.push(SnapBinding {
                arrow_id,
                side: EndpointSide::Start,
                target_shape_id: moved_shape,
                distance: outcome.distance,
                inside: outcome.inside,
            });
        }
        if plan_end
            && let Some(outcome) = end_hit
            && let ArrowEndpoint::Free(free_point) = end
            && validate_candidate_binding(
                &trial_doc,
                arrow_id,
                EndpointSide::End,
                free_point,
                moved_shape,
            )
            .is_some()
        {
            let Some(candidate_doc) =
                bind_endpoint_clone(&trial_doc, arrow_id, EndpointSide::End, moved_shape)
            else {
                continue;
            };
            trial_doc = candidate_doc;
            bindings.push(SnapBinding {
                arrow_id,
                side: EndpointSide::End,
                target_shape_id: moved_shape,
                distance: outcome.distance,
                inside: outcome.inside,
            });
        }
    }

    Some(ReverseSnapPlan {
        changed: !bindings.is_empty(),
        bindings,
    })
}

fn free_endpoint_hits_moved(
    shapes: &[ShapeCandidate],
    endpoint: ArrowEndpoint,
    moved_shape: ElementId,
    snap_threshold: f64,
) -> Option<CandidateOutcome> {
    let ArrowEndpoint::Free(point) = endpoint else {
        return None;
    };
    let best = best_candidate(shapes.iter().copied(), point, snap_threshold)?;
    (best.id == moved_shape).then_some(best)
}

fn best_candidate(
    shapes: impl IntoIterator<Item = ShapeCandidate>,
    point: Point,
    snap_threshold: f64,
) -> Option<CandidateOutcome> {
    if !snap_threshold.is_finite() || snap_threshold < 0.0 {
        return None;
    }
    let mut best: Option<(ShapeCandidate, OutlineProximity)> = None;
    for shape in shapes {
        // 候选几何距离唯一入口：无效几何（None）直接排除。
        let Some(proximity) =
            outline_proximity(shape.kind, shape.bounds, shape.corner_radius, point)
        else {
            continue;
        };
        if !proximity.distance.is_finite() {
            continue;
        }
        if !proximity.inside && proximity.distance > snap_threshold {
            continue;
        }
        let is_better = match &best {
            None => true,
            Some((current, current_proximity)) => candidate_is_better(
                &shape,
                proximity.inside,
                proximity.distance,
                current,
                current_proximity.inside,
                current_proximity.distance,
            ),
        };
        if is_better {
            best = Some((shape, proximity));
        }
    }
    best.map(|(shape, proximity)| CandidateOutcome {
        id: shape.id,
        inside: proximity.inside,
        distance: proximity.distance,
    })
}

fn candidate_is_better(
    candidate: &ShapeCandidate,
    candidate_inside: bool,
    candidate_distance: f64,
    current: &ShapeCandidate,
    current_inside: bool,
    current_distance: f64,
) -> bool {
    if candidate_inside != current_inside {
        return candidate_inside;
    }
    if candidate_inside {
        return candidate_order_better(candidate, current);
    }
    match candidate_distance.total_cmp(&current_distance) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => candidate_order_better(candidate, current),
    }
}

fn candidate_order_better(candidate: &ShapeCandidate, current: &ShapeCandidate) -> bool {
    if candidate.order != current.order {
        return candidate.order > current.order;
    }
    candidate.id < current.id
}

/// 在箭头副本中替换一个端点为绑定目标；要求该端点当前仍为 Free。
fn bind_endpoint_clone(
    doc: &Document,
    arrow_id: ElementId,
    side: EndpointSide,
    target_shape_id: ElementId,
) -> Option<Document> {
    let mut candidate_doc = doc.clone();
    let element = candidate_doc.elements_mut().get_mut(arrow_id)?;
    let ElementKind::Arrow { start, end, .. } = &mut element.kind else {
        return None;
    };
    match side {
        EndpointSide::Start => {
            if !matches!(start, ArrowEndpoint::Free(_)) {
                return None;
            }
            *start = ArrowEndpoint::Bound(target_shape_id);
        }
        EndpointSide::End => {
            if !matches!(end, ArrowEndpoint::Free(_)) {
                return None;
            }
            *end = ArrowEndpoint::Bound(target_shape_id);
        }
    }
    Some(candidate_doc)
}

fn arrow_endpoints(doc: &Document, arrow_id: ElementId) -> Option<(ArrowEndpoint, ArrowEndpoint)> {
    let element = doc.elements().get(arrow_id)?;
    match &element.kind {
        ElementKind::Arrow { start, end, .. } => Some((*start, *end)),
        _ => None,
    }
}

/// 验证单个候选绑定（只检查该端点与方向，不依赖其他端点的几何有效性）。
fn validate_candidate_binding(
    doc_before: &Document,
    arrow_id: ElementId,
    side: EndpointSide,
    free_point: Point,
    target_shape_id: ElementId,
) -> Option<()> {
    let (old_start, old_end) = arrow_endpoints(doc_before, arrow_id)?;
    let (old_p, old_q) = doc_before
        .elements()
        .arrow_points_for(arrow_id, old_start, old_end)?;
    if ![old_p.x, old_p.y, old_q.x, old_q.y]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    let (other_before, free_side_before) = match side {
        EndpointSide::Start => (old_q, old_p),
        EndpointSide::End => (old_p, old_q),
    };
    if free_side_before != free_point {
        // 自由端被中点回退替换时，不能当作合法方向基准。
        return None;
    }

    let candidate_doc = bind_endpoint_clone(doc_before, arrow_id, side, target_shape_id)?;
    let (new_start, new_end) = arrow_endpoints(&candidate_doc, arrow_id)?;
    candidate_doc
        .elements()
        .arrow_route_for(arrow_id, new_start, new_end)?;
    let (new_p, new_q) = candidate_doc
        .elements()
        .arrow_points_for(arrow_id, new_start, new_end)?;
    if ![new_p.x, new_p.y, new_q.x, new_q.y]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    let length = (new_p.x - new_q.x).hypot(new_p.y - new_q.y);
    if !length.is_finite() || length <= MIN_ARROW_LENGTH {
        return None;
    }
    let (other_after, target_point) = match side {
        EndpointSide::Start => (new_q, new_p),
        EndpointSide::End => (new_p, new_q),
    };
    if !bound_point_on_outline(
        &candidate_doc,
        target_shape_id,
        new_start,
        new_end,
        side,
        target_point,
    ) {
        return None;
    }
    for other in [other_before, other_after] {
        if !direction_preserved(free_point, target_point, other) {
            return None;
        }
    }
    Some(())
}

fn direction_preserved(free_point: Point, bound_point: Point, other: Point) -> bool {
    let v0x = free_point.x - other.x;
    let v0y = free_point.y - other.y;
    let v1x = bound_point.x - other.x;
    let v1y = bound_point.y - other.y;
    let len0 = v0x.hypot(v0y);
    let len1 = v1x.hypot(v1y);
    if !len0.is_finite()
        || !len1.is_finite()
        || len0 <= MIN_ARROW_LENGTH
        || len1 <= MIN_ARROW_LENGTH
    {
        return false;
    }
    let dot = (v0x / len0) * (v1x / len1) + (v0y / len0) * (v1y / len1);
    dot.is_finite() && dot > 0.0
}

/// 把计划绑定应用到文档（调用方负责在副本上操作，失败时可整体丢弃）。
pub(crate) fn apply_plan(doc: &mut Document, plan: &ReverseSnapPlan) -> bool {
    for binding in &plan.bindings {
        let Some(element) = doc.elements_mut().get_mut(binding.arrow_id) else {
            return false;
        };
        let ElementKind::Arrow { start, end, .. } = &mut element.kind else {
            return false;
        };
        match binding.side {
            EndpointSide::Start => {
                if !matches!(start, ArrowEndpoint::Free(_)) {
                    return false;
                }
                *start = ArrowEndpoint::Bound(binding.target_shape_id);
            }
            EndpointSide::End => {
                if !matches!(end, ArrowEndpoint::Free(_)) {
                    return false;
                }
                *end = ArrowEndpoint::Bound(binding.target_shape_id);
            }
        }
    }
    true
}

/// 最终整体验证所有受影响箭头：两端合法、轮廓解析正确、无回退。
pub(crate) fn validate_affected_arrows(doc: &Document, affected: &[ElementId]) -> bool {
    affected
        .iter()
        .all(|&arrow_id| validate_arrow_complete(doc, arrow_id))
}

fn validate_arrow_complete(doc: &Document, arrow_id: ElementId) -> bool {
    let Some((start, end)) = arrow_endpoints(doc, arrow_id) else {
        return false;
    };
    if doc
        .elements()
        .arrow_route_for(arrow_id, start, end)
        .is_none()
    {
        return false;
    }
    let Some((p, q)) = doc.elements().arrow_points_for(arrow_id, start, end) else {
        return false;
    };
    if ![p.x, p.y, q.x, q.y].into_iter().all(f64::is_finite) {
        return false;
    }
    let length = (p.x - q.x).hypot(p.y - q.y);
    if !length.is_finite() || length <= MIN_ARROW_LENGTH {
        return false;
    }
    validate_endpoint(doc, start, end, EndpointSide::Start, p)
        && validate_endpoint(doc, start, end, EndpointSide::End, q)
}

fn validate_endpoint(
    doc: &Document,
    start: ArrowEndpoint,
    end: ArrowEndpoint,
    side: EndpointSide,
    resolved: Point,
) -> bool {
    let endpoint = match side {
        EndpointSide::Start => start,
        EndpointSide::End => end,
    };
    match endpoint {
        ArrowEndpoint::Free(point) => resolved == point && point_is_finite(point),
        ArrowEndpoint::Bound(id) => bound_point_on_outline(doc, id, start, end, side, resolved),
        ArrowEndpoint::Fixed { target, direction } => {
            doc.elements().fixed_endpoint_point(target, direction) == Some(resolved)
        }
    }
}

fn point_is_finite(point: Point) -> bool {
    point.x.is_finite() && point.y.is_finite()
}

/// 验证 Bound 端解析点确实来自有效目标形状的轮廓解析（不是中心/中点/原点回退）。
fn bound_point_on_outline(
    doc: &Document,
    target_shape_id: ElementId,
    start: ArrowEndpoint,
    end: ArrowEndpoint,
    side: EndpointSide,
    resolved: Point,
) -> bool {
    if !point_is_finite(resolved) {
        return false;
    }
    let Some(element) = doc.elements().get(target_shape_id) else {
        return false;
    };
    let ElementKind::Shape { kind, bounds, .. } = &element.kind else {
        return false;
    };
    if !bounds_valid(*bounds) {
        return false;
    }
    let radius = f64::from(element.style.corner_radius);
    if !radius.is_finite() {
        return false;
    }
    let Some(proximity) = outline_proximity(*kind, *bounds, radius, resolved) else {
        return false;
    };
    // 轮廓查询只能作为辅助条件，不能单独当作边界证明。
    if !proximity.inside || proximity.distance != 0.0 {
        return false;
    }
    let other = match side {
        EndpointSide::Start => end,
        EndpointSide::End => start,
    };
    let Some(toward) = doc.elements().endpoint_position(other) else {
        return false;
    };
    if !point_is_finite(toward) {
        return false;
    }
    let expected = boundary_point(*kind, *bounds, radius, toward);
    point_is_finite(expected) && expected == resolved
}

fn bounds_valid(bounds: Rect) -> bool {
    let values = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    if !values.iter().all(|value| value.is_finite()) {
        return false;
    }
    let width = bounds.max_x - bounds.min_x;
    let height = bounds.max_y - bounds.min_y;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return false;
    }
    let center = bounds.center();
    point_is_finite(center)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn equal_order_candidates_use_element_id_as_final_tie_breaker() {
        let candidate = ShapeCandidate {
            id: ElementId(7),
            order: 3,
            kind: ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            corner_radius: 0.0,
        };
        let current = ShapeCandidate {
            id: ElementId(9),
            order: 3,
            kind: ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 10.0, 10.0),
            corner_radius: 0.0,
        };
        assert!(candidate_is_better(
            &candidate, true, 0.0, &current, true, 0.0
        ));
        assert!(!candidate_is_better(
            &current, true, 0.0, &candidate, true, 0.0
        ));
        assert!(candidate_is_better(
            &candidate, false, 5.0, &current, false, 5.0
        ));
        assert!(!candidate_is_better(
            &current, false, 5.0, &candidate, false, 5.0
        ));
    }
}
