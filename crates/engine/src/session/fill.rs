use lineto_doc::{BrushFill, BrushStyle, Document, Element, ElementKind, Style, boundary_point};
use lineto_geom::{MAX_ENCLOSURE_SEGMENTS, Point, Segment, enclosing_face, polygon_edges};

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
        if element.style.stroke[3] == 0 && !(element.is_shape() && element.style.fill[3] != 0) {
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
                let points = store.polygon_outline(element.id).unwrap_or_else(|| {
                    let center = bounds.center();
                    // Sample in normalized shape coordinates so wide or tall
                    // ellipses keep evenly spaced points around their outline.
                    (0..96)
                        .map(|i| {
                            let angle = f64::from(i) * std::f64::consts::TAU / 96.0;
                            let towards = Point::new(
                                center.x + angle.cos() * bounds.width(),
                                center.y + angle.sin() * bounds.height(),
                            );
                            boundary_point(
                                *kind,
                                *bounds,
                                f64::from(element.style.corner_radius),
                                towards,
                            )
                        })
                        .collect()
                });
                for edge in polygon_edges(&points) {
                    push(edge.start, edge.end);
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
