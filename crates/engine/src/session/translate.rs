use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind};

use super::{
    PlannedCommand, SelectionChange, ensure_unlocked, offset_rect, planned, valid_frame_bounds,
};

pub(super) fn plan(
    doc: &Document,
    ids: &[ElementId],
    dx: f64,
    dy: f64,
) -> Result<PlannedCommand, &'static str> {
    let store = doc.elements();
    let roots: Vec<_> = ids
        .iter()
        .copied()
        .filter(|&id| ensure_unlocked(doc, id).is_ok())
        .collect();
    let mut targets = store.groups_with_descendants(&roots);
    if targets.iter().any(|&id| store.is_locked(id)) {
        return Err("locked_member");
    }
    if !dx.is_finite() || !dy.is_finite() {
        return Err("invalid_parameters");
    }
    if targets.is_empty() {
        return Err("missing_target");
    }
    let mut found = false;
    let mut changed = false;
    for id in &targets {
        match doc.elements().get(*id).map(|e| &e.kind) {
            Some(ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. }) => {
                found = true;
                let moved = offset_rect(*bounds, dx, dy);
                if ![moved.min_x, moved.min_y, moved.max_x, moved.max_y]
                    .into_iter()
                    .all(f64::is_finite)
                {
                    return Err("invalid_geometry");
                }
                changed |= moved != *bounds;
            }
            Some(ElementKind::Image { bounds, data }) => {
                found = true;
                let next = offset_rect(*bounds, dx, dy);
                if !lineto_doc::valid_image_bounds(next, data) {
                    return Err("invalid_geometry");
                }
                changed |= next != *bounds;
            }
            Some(ElementKind::Frame { bounds, .. } | ElementKind::Webpage { bounds, .. }) => {
                found = true;
                let next = offset_rect(*bounds, dx, dy);
                if !valid_frame_bounds(next) {
                    return Err("invalid_geometry");
                }
                changed |= next != *bounds;
            }
            Some(ElementKind::Arrow { start, end, .. }) => {
                found = true;
                let (a, b) = (start.translated(dx, dy), end.translated(dx, dy));
                if [a, b].into_iter().any(
                    |e| matches!(e, ArrowEndpoint::Free(p) if !p.x.is_finite() || !p.y.is_finite()),
                ) {
                    return Err("invalid_geometry");
                }
                changed |= a != *start || b != *end;
            }
            Some(ElementKind::Stroke { points }) => {
                found = true;
                for point in points {
                    let moved = lineto_geom::Point::new(point.x + dx, point.y + dy);
                    if !moved.x.is_finite() || !moved.y.is_finite() {
                        return Err("invalid_geometry");
                    }
                    changed |= moved != *point;
                }
            }
            None => {}
        }
    }
    if !changed {
        return Err(if found { "unchanged" } else { "missing_target" });
    }
    let mut next = doc.clone();
    let mut changed_arrows = Vec::new();
    for id in &targets {
        if let Some(element) = next.elements_mut().get_mut(*id) {
            match &mut element.kind {
                ElementKind::Shape { bounds, .. }
                | ElementKind::Text { bounds, .. }
                | ElementKind::Image { bounds, .. }
                | ElementKind::Frame { bounds, .. }
                | ElementKind::Webpage { bounds, .. } => {
                    bounds.min_x += dx;
                    bounds.max_x += dx;
                    bounds.min_y += dy;
                    bounds.max_y += dy;
                }
                ElementKind::Arrow { start, end, .. } => {
                    let next_start = start.translated(dx, dy);
                    let next_end = end.translated(dx, dy);
                    if next_start != *start || next_end != *end {
                        *start = next_start;
                        *end = next_end;
                        changed_arrows.push(*id);
                    }
                }
                ElementKind::Stroke { points } => {
                    for point in points {
                        point.x += dx;
                        point.y += dy;
                    }
                }
            }
        }
    }
    for id in changed_arrows {
        let group = store.group_of(id);
        if group.is_none_or(|members| {
            store
                .get(id)
                .and_then(|e| match &e.kind {
                    ElementKind::Arrow { start, .. } => start.binding(),
                    _ => None,
                })
                .is_none_or(|anchor| !members.contains(&anchor))
        }) {
            next.elements_mut().clear_shared_arrow_start(id);
        }
    }
    targets.retain(|&id| next.elements().get(id) != doc.elements().get(id));
    let mut frame_candidates = roots;
    for &id in &targets {
        if (store.container_of(id).is_some() || store.group_of(id).is_some())
            && !frame_candidates.contains(&id)
        {
            frame_candidates.push(id);
        }
    }
    let mut result = planned(next, SelectionChange::Keep, targets);
    result.assign_frames_after = frame_candidates;
    Ok(result)
}
