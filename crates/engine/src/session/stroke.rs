use lineto_doc::{Document, Element, ElementId, ElementKind, Style};
use lineto_geom::{Point, Rect, valid_polygon};

use super::{PlannedCommand, SelectionChange, planned};

pub(super) fn plan(
    doc: &Document,
    points: &[Point],
    style: &Style,
) -> Result<PlannedCommand, &'static str> {
    if !lineto_doc::valid_stroke_points(points) {
        return Err("invalid_geometry");
    }
    if !style.brush.is_persistent() {
        return Err("invalid_style");
    }
    let mut next = doc.clone();
    let id = next.alloc_id();
    let name = next.next_name("笔迹");
    next.add(Element {
        id,
        name,
        kind: ElementKind::Stroke {
            points: points.to_vec(),
        },
        style: style.clone(),
        locked: false,
        z: 0,
    });
    let mut result = planned(next, SelectionChange::Clear, vec![id]);
    result.assign_frames_after = vec![id];
    Ok(result)
}

pub(super) fn plan_vertices(
    doc: &Document,
    id: ElementId,
    points: &[Point],
) -> Result<PlannedCommand, &'static str> {
    let original = doc.elements().editable_outline(id).ok_or("not_editable")?;
    if original == points {
        return Err("unchanged");
    }
    if !valid_polygon(points) {
        return Err("invalid_outline");
    }
    let mut next = doc.clone();
    let element = next.elements_mut().get_mut(id).ok_or("missing_target")?;
    match &mut element.kind {
        ElementKind::Shape { bounds, .. } => {
            let first = points[0];
            let rect = points
                .iter()
                .copied()
                .fold(Rect::from_points(first, first), |r, p| {
                    r.union(Rect::from_points(p, p))
                });
            let (width, height) = (rect.width(), rect.height());
            if !width.is_finite() || !height.is_finite() || width <= 1e-9 || height <= 1e-9 {
                return Err("invalid_outline");
            }
            let normalized = points
                .iter()
                .map(|p| Point::new((p.x - rect.min_x) / width, (p.y - rect.min_y) / height))
                .collect();
            *bounds = rect;
            next.elements_mut().restore_outline(id, normalized)?;
        }
        ElementKind::Stroke { points: stroke } => {
            *stroke = points.to_vec();
            stroke.push(points[0]);
            element.style.brush.smoothing = 0;
        }
        _ => return Err("not_editable"),
    }
    let mut result = planned(next, SelectionChange::Keep, vec![id]);
    result.assign_frames_after = vec![id];
    Ok(result)
}
