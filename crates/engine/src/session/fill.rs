use lineto_doc::{BrushFill, BrushStyle, Document, Element, ElementKind, ShapeKind, Style};
use lineto_geom::{MAX_ENCLOSURE_SEGMENTS, Point, Rect, Segment, enclosing_face};

use super::{PlannedCommand, SelectionChange, planned};

pub(super) fn plan(
    doc: &Document,
    pointer: Point,
    color: [u8; 4],
) -> Result<PlannedCommand, &'static str> {
    if color[3] == 0 {
        return Err("invisible_fill");
    }
    let segments = boundaries(doc)?;
    let mut points = enclosing_face(&segments, pointer).ok_or("no_enclosed_region")?;
    points.push(points[0]);
    if !lineto_doc::valid_stroke_points(&points) {
        return Err("invalid_geometry");
    }
    let mut next = doc.clone();
    let id = next.alloc_id();
    next.add(Element {
        id,
        name: next.next_name("区域填色"),
        kind: ElementKind::Stroke { points },
        style: Style {
            fill: color,
            stroke: [0; 4],
            brush: BrushStyle {
                fill: BrushFill::Solid,
                smoothing: 0,
                pressure: 0,
                ..BrushStyle::default()
            },
            ..Style::default()
        },
        locked: false,
        z: 0,
    });
    let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
    result.assign_frames_after = vec![id];
    Ok(result)
}

fn boundaries(doc: &Document) -> Result<Vec<Segment>, &'static str> {
    let store = doc.elements();
    let clips = store.frame_clips();
    let mut segments = Vec::new();
    for element in store.visible_in_draw_order() {
        if element.style.stroke[3] == 0 {
            continue;
        }
        let mut push = |a, b| {
            let segment = Segment::new(a, b);
            let segment = match clips.get(&element.id) {
                Some(clip) => segment.clip_to_rect(*clip),
                None => Some(segment),
            };
            if let Some(segment) = segment
                && segment.start != segment.end
                && segments.len() <= MAX_ENCLOSURE_SEGMENTS
            {
                segments.push(segment);
            }
        };
        match &element.kind {
            ElementKind::Stroke { points } => {
                let mut last = None;
                lineto_doc::stroke_samples(points, element.style.brush, |point, _| {
                    if let Some(previous) = last.replace(point) {
                        push(previous, point);
                    }
                });
                if lineto_doc::stroke_closed(points, &element.style)
                    && let (Some(&first), Some(last)) = (points.first(), last)
                {
                    push(last, first);
                }
            }
            ElementKind::Arrow { start, end, .. } => {
                if let Some(route) = store.arrow_route_for(element.id, *start, *end) {
                    for pair in route.windows(2) {
                        push(pair[0], pair[1]);
                    }
                }
            }
            ElementKind::Shape { kind, bounds, .. } => {
                if let Some(points) = polygon(*kind, *bounds) {
                    for i in 0..points.len() {
                        push(points[i], points[(i + 1) % points.len()]);
                    }
                }
            }
            _ => {}
        }
        if segments.len() > MAX_ENCLOSURE_SEGMENTS {
            return Err("boundary_complexity");
        }
    }
    Ok(segments)
}

fn polygon(kind: ShapeKind, bounds: Rect) -> Option<[Point; 4]> {
    let Rect {
        min_x,
        min_y,
        max_x,
        max_y,
    } = bounds;
    let center = bounds.center();
    match kind {
        ShapeKind::Rect => Some([
            Point::new(min_x, min_y),
            Point::new(max_x, min_y),
            Point::new(max_x, max_y),
            Point::new(min_x, max_y),
        ]),
        ShapeKind::Diamond => Some([
            Point::new(center.x, min_y),
            Point::new(max_x, center.y),
            Point::new(center.x, max_y),
            Point::new(min_x, center.y),
        ]),
        _ => None,
    }
}
