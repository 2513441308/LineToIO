//! 文档坐标下的命中查询：点选、橡皮与工具预览共用，不依赖界面。
//!
//! 阈值按屏幕像素定义，由调用方按当前缩放换算成文档单位，保证交互范围不随缩放变化。

use lineto_doc::{Document, Element, ElementId, ElementKind, ElementStore, Style};
use lineto_geom::{Point, Rect, Segment};

/// 一组屏幕像素阈值换算到文档单位后的命中范围。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitTolerance {
    pub stroke: f64,
    pub arrow: f64,
    pub frame_edge: f64,
    pub frame_title: f64,
}

impl HitTolerance {
    /// `zoom` 为屏幕像素/文档单位，1.0 表示 100%。
    pub fn for_zoom(zoom: f64) -> Self {
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        Self {
            stroke: 4.0 / zoom,
            arrow: 6.0 / zoom,
            frame_edge: 5.0 / zoom,
            frame_title: 22.0 / zoom,
        }
    }
}

impl Default for HitTolerance {
    fn default() -> Self {
        Self::for_zoom(1.0)
    }
}

/// 笔迹是否被一段扫掠线段命中：支持闭合填充面与按压力变化的中心线宽度。
fn stroke_hit(points: &[Point], sweep: Segment, tolerance: f64, style: &Style) -> bool {
    if lineto_doc::stroke_closed(points, style)
        && style.fill[3] > 0
        && (lineto_geom::polygon_contains(points, sweep.start)
            || lineto_geom::polygon_contains(points, sweep.end))
    {
        return true;
    }
    let mut previous = None;
    let mut hit = false;
    lineto_doc::stroke_samples(points, style.brush, |point, pressure| {
        let (last, last_pressure) = previous.unwrap_or((point, pressure));
        let radius = f64::from(style.stroke_width * pressure.max(last_pressure)) * 0.5;
        hit = hit || sweep.distance_to_segment(Segment::new(last, point)) <= tolerance + radius;
        previous = Some((point, pressure));
    });
    hit
}

/// Geometry used for point hits on shapes. Text, images and webpage cards
/// remain rectangular; arrows, strokes and frames keep their own hit rules.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ShapeHitMode {
    #[default]
    Bounds,
    /// Test the analytic outline interior plus an exterior margin in document units.
    /// Frame clipping still applies to the pointer itself.
    Outline { margin: f64 },
}

/// Desktop-compatible, topmost hit test. Shapes use their bounding boxes.
pub fn hit_test(doc: &Document, point: Point, tolerance: &HitTolerance) -> Option<ElementId> {
    hit_test_with_shape_mode(doc, point, tolerance, ShapeHitMode::Bounds)
}

/// Topmost hit at a document point, with explicit shape geometry.
pub fn hit_test_with_shape_mode(
    doc: &Document,
    point: Point,
    tolerance: &HitTolerance,
    shapes: ShapeHitMode,
) -> Option<ElementId> {
    let elements = doc.elements();
    let clips = elements.frame_clips();
    hit_candidates(
        elements,
        elements.iter_rev(),
        |id| clips.get(&id).copied(),
        point,
        tolerance,
        shapes,
    )
}

pub(crate) fn hit_candidates<'a>(
    elements: &ElementStore,
    candidates: impl IntoIterator<Item = &'a Element>,
    clip_of: impl Fn(ElementId) -> Option<Rect>,
    point: Point,
    tolerance: &HitTolerance,
    shapes: ShapeHitMode,
) -> Option<ElementId> {
    if matches!(shapes, ShapeHitMode::Outline { margin } if !margin.is_finite() || margin < 0.0) {
        return None;
    }
    for element in candidates {
        if clip_of(element.id).is_some_and(|clip| !clip.contains(point)) {
            continue;
        }
        match &element.kind {
            ElementKind::Frame { bounds, .. } => {
                let edge = bounds.contains(point)
                    && (point.x - bounds.min_x < tolerance.frame_edge
                        || bounds.max_x - point.x < tolerance.frame_edge
                        || point.y - bounds.min_y < tolerance.frame_edge
                        || bounds.max_y - point.y < tolerance.frame_edge);
                let title = Rect::new(
                    bounds.min_x,
                    bounds.min_y - tolerance.frame_title,
                    bounds.max_x,
                    bounds.min_y,
                );
                if edge || title.contains(point) {
                    return Some(element.id);
                }
            }
            ElementKind::Stroke { points } => {
                if stroke_hit(
                    points,
                    Segment::new(point, point),
                    tolerance.stroke,
                    &element.style,
                ) {
                    return Some(element.id);
                }
            }
            ElementKind::Shape { kind, bounds, .. } => {
                let hit = match shapes {
                    ShapeHitMode::Bounds => bounds.contains(point),
                    ShapeHitMode::Outline { margin } => lineto_doc::outline_proximity(
                        *kind,
                        *bounds,
                        f64::from(element.style.corner_radius),
                        point,
                    )
                    .is_some_and(|proximity| proximity.distance <= margin),
                };
                if hit {
                    return Some(element.id);
                }
            }
            ElementKind::Text { bounds, .. }
            | ElementKind::Webpage { bounds, .. }
            | ElementKind::Image { bounds, .. } => {
                if bounds.contains(point) {
                    return Some(element.id);
                }
            }
            ElementKind::Arrow { start, end, .. } => {
                let Some(route) = elements.arrow_route_for(element.id, *start, *end) else {
                    continue;
                };
                if route.windows(2).any(|pair| {
                    Segment::new(pair[0], pair[1]).distance_to_point(point) < tolerance.arrow
                }) {
                    return Some(element.id);
                }
            }
        }
    }
    None
}

/// Marquee selection with the desktop's existing bounds policy: frames must be
/// contained, other visible bounds must touch or intersect the rectangle.
/// Locked objects remain selectable. Results are in bottom-to-top draw order.
pub fn elements_in_marquee(doc: &Document, area: Rect) -> Vec<ElementId> {
    let elements = doc.elements();
    let clips = elements.frame_clips();
    marquee_candidates(
        elements,
        elements.iter(),
        |id| clips.get(&id).copied(),
        area,
    )
}

pub(crate) fn marquee_candidates<'a>(
    elements: &ElementStore,
    candidates: impl IntoIterator<Item = &'a Element>,
    clip_of: impl Fn(ElementId) -> Option<Rect>,
    area: Rect,
) -> Vec<ElementId> {
    candidates
        .into_iter()
        .filter_map(|element| {
            let bounds = elements.content_bounds(element)?;
            let bounds = match clip_of(element.id) {
                Some(clip) => bounds.intersection(clip)?,
                None => bounds,
            };
            let hit = if matches!(element.kind, ElementKind::Frame { .. }) {
                area.contains_rect(bounds)
            } else {
                area.intersects(bounds)
            };
            hit.then_some(element.id)
        })
        .collect()
}

/// 扫过一段线段的未锁定笔迹编号，按绘制顺序返回；已命中的编号由调用方去重。
pub fn strokes_in_sweep(
    doc: &Document,
    sweep: Segment,
    tolerance: f64,
    already_hit: impl Fn(ElementId) -> bool,
) -> Vec<ElementId> {
    sweep_candidates(doc.elements().iter(), sweep, tolerance, already_hit)
}

pub(crate) fn sweep_candidates<'a>(
    candidates: impl IntoIterator<Item = &'a Element>,
    sweep: Segment,
    tolerance: f64,
    already_hit: impl Fn(ElementId) -> bool,
) -> Vec<ElementId> {
    candidates
        .into_iter()
        .filter(|element| !element.locked && !already_hit(element.id))
        .filter_map(|element| {
            let ElementKind::Stroke { points } = &element.kind else {
                return None;
            };
            stroke_hit(points, sweep, tolerance, &element.style).then_some(element.id)
        })
        .collect()
}

#[cfg(test)]
// 测试里失败就该立刻中断，允许 expect/panic；生产代码仍然禁止。
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use lineto_doc::{ShapeKind, Style};
    use lineto_geom::Rect;

    fn add_shape(doc: &mut Document, bounds: Rect) -> ElementId {
        let id = doc.alloc_id();
        doc.add(lineto_doc::Element {
            id,
            name: "矩形".to_owned(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds,
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        id
    }

    fn add_stroke(doc: &mut Document, points: Vec<Point>, locked: bool) -> ElementId {
        let id = doc.alloc_id();
        doc.add(lineto_doc::Element {
            id,
            name: "笔迹".to_owned(),
            kind: ElementKind::Stroke { points },
            style: Style::default(),
            locked,
            z: 0,
        });
        id
    }

    #[test]
    fn hit_test_prefers_topmost_and_skips_outside_shapes() {
        let mut doc = Document::new();
        let lower = add_shape(&mut doc, Rect::new(0.0, 0.0, 100.0, 100.0));
        let upper = add_shape(&mut doc, Rect::new(50.0, 50.0, 150.0, 150.0));
        let tolerance = HitTolerance::default();
        assert_eq!(
            hit_test(&doc, Point::new(75.0, 75.0), &tolerance),
            Some(upper)
        );
        assert_eq!(
            hit_test(&doc, Point::new(25.0, 25.0), &tolerance),
            Some(lower)
        );
        assert_eq!(hit_test(&doc, Point::new(300.0, 300.0), &tolerance), None);
    }

    #[test]
    fn outline_hits_skip_empty_shape_corners_without_changing_default_hits() {
        let mut doc = Document::new();
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        let lower = add_shape(&mut doc, bounds);
        let upper = add_shape(&mut doc, bounds);
        if let Some(lineto_doc::Element {
            kind: ElementKind::Shape { kind, .. },
            ..
        }) = doc.elements_mut().get_mut(upper)
        {
            *kind = ShapeKind::Diamond;
        }
        let tolerance = HitTolerance::default();
        let exact = ShapeHitMode::Outline { margin: 0.0 };
        let corner = Point::new(5.0, 5.0);
        assert_eq!(hit_test(&doc, corner, &tolerance), Some(upper));
        assert_eq!(
            hit_test_with_shape_mode(&doc, corner, &tolerance, exact),
            Some(lower)
        );
        assert_eq!(
            hit_test_with_shape_mode(&doc, Point::new(25.0, 25.0), &tolerance, exact),
            Some(upper)
        );
        assert_eq!(
            hit_test_with_shape_mode(
                &doc,
                Point::new(24.0, 24.0),
                &tolerance,
                ShapeHitMode::Outline { margin: 1.5 }
            ),
            Some(upper)
        );
        assert_eq!(
            hit_test_with_shape_mode(
                &doc,
                corner,
                &tolerance,
                ShapeHitMode::Outline { margin: f64::NAN }
            ),
            None
        );
    }

    #[test]
    fn hit_test_respects_frame_clip_and_title() {
        let mut doc = Document::new();
        let shape = add_shape(&mut doc, Rect::new(30.0, 20.0, 140.0, 80.0));
        let frame = doc.alloc_id();
        doc.add(lineto_doc::Element {
            id: frame,
            name: "画框".into(),
            kind: ElementKind::Frame {
                bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
                members: vec![shape],
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        let tolerance = HitTolerance::for_zoom(2.0);
        assert_eq!(
            hit_test(&doc, Point::new(70.0, 50.0), &tolerance),
            Some(shape)
        );
        assert_eq!(hit_test(&doc, Point::new(120.0, 50.0), &tolerance), None);
        assert_eq!(
            hit_test(&doc, Point::new(50.0, -10.0), &tolerance),
            Some(frame)
        );
        assert_eq!(hit_test(&doc, Point::new(50.0, -12.0), &tolerance), None);
    }

    #[test]
    fn marquee_requires_frame_containment_and_uses_clipped_bounds_in_draw_order() {
        let mut doc = Document::new();
        let lower = add_shape(&mut doc, Rect::new(30.0, 20.0, 140.0, 80.0));
        let upper = add_shape(&mut doc, Rect::new(90.0, 30.0, 150.0, 70.0));
        doc.elements_mut()
            .get_mut(upper)
            .expect("upper object")
            .locked = true;
        let frame = doc.alloc_id();
        doc.add(lineto_doc::Element {
            id: frame,
            name: String::new(),
            kind: ElementKind::Frame {
                bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
                members: vec![lower],
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        assert_eq!(
            elements_in_marquee(&doc, Rect::new(100.0, 35.0, 101.0, 60.0)),
            vec![lower, upper]
        );
        assert_eq!(
            elements_in_marquee(&doc, Rect::new(101.0, 35.0, 110.0, 60.0)),
            vec![upper]
        );
        assert_eq!(
            elements_in_marquee(&doc, Rect::new(0.0, 0.0, 100.0, 100.0)),
            vec![lower, upper, frame]
        );
        doc.elements_mut().move_to(upper, 0);
        assert_eq!(
            elements_in_marquee(&doc, Rect::new(0.0, 0.0, 100.0, 100.0)),
            vec![upper, lower, frame]
        );
    }

    #[test]
    fn stroke_hit_uses_sweep_distance_and_pressure_width() {
        let points = vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        let style = Style::default();
        let sweep = Segment::new(Point::new(50.0, 1.5), Point::new(50.0, 1.5));
        assert!(stroke_hit(&points, sweep, 1.0, &style));
        let outside = Segment::new(Point::new(50.0, 1.5), Point::new(50.0, 1.5));
        assert!(!stroke_hit(&points, outside, 0.0, &style));
        let far = Segment::new(Point::new(50.0, 40.0), Point::new(50.0, 40.0));
        assert!(!stroke_hit(&points, far, 1.0, &style));
    }

    #[test]
    fn strokes_in_sweep_skips_locked_and_already_hit() {
        let mut doc = Document::new();
        let first = add_stroke(
            &mut doc,
            vec![Point::new(0.0, 0.0), Point::new(100.0, 0.0)],
            false,
        );
        let locked = add_stroke(
            &mut doc,
            vec![Point::new(0.0, 10.0), Point::new(100.0, 10.0)],
            true,
        );
        let sweep = Segment::new(Point::new(50.0, -5.0), Point::new(50.0, 15.0));
        let hits = strokes_in_sweep(&doc, sweep, 1.0, |_| false);
        assert_eq!(hits, vec![first]);
        let filtered = strokes_in_sweep(&doc, sweep, 1.0, |id| id == first);
        assert!(filtered.is_empty());
        assert_ne!(locked, first);
    }
}
