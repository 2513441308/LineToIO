use lineto_doc::{Document, Element, ElementKind, Style};
use lineto_geom::Point;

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
