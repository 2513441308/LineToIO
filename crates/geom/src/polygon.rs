//! 多边形点包含判断。

use crate::{Point, Segment, SegmentIntersection};

pub fn polygon_edges(points: &[Point]) -> impl Iterator<Item = Segment> {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(&a, &b)| Segment::new(a, b))
}

/// Edit a simple, nondegenerate contour with an implicit closing edge.
pub fn valid_polygon(points: &[Point]) -> bool {
    if !(3..=256).contains(&points.len())
        || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return false;
    }
    let origin = points[0];
    let edges: Vec<_> = polygon_edges(points).collect();
    let twice_area: f64 = edges
        .iter()
        .map(|edge| {
            let (a, b) = (edge.start, edge.end);
            (a.x - origin.x) * (b.y - origin.y) - (a.y - origin.y) * (b.x - origin.x)
        })
        .sum();
    if !twice_area.is_finite() || twice_area.abs() < 1e-12 {
        return false;
    }
    for (i, edge) in edges.iter().enumerate() {
        if edge.start.distance(edge.end) <= 1e-9 {
            return false;
        }
        for (j, other) in edges.iter().enumerate().skip(i + 1) {
            match edge.relation(*other) {
                Some(SegmentIntersection::Disjoint) => {}
                Some(SegmentIntersection::Point(_))
                    if j == i + 1 || (i == 0 && j + 1 == edges.len()) => {}
                _ => return false,
            }
        }
    }
    true
}

/// 偶奇规则判断点是否在多边形内部，边界按现有填充命中语义处理。
pub fn polygon_contains(points: &[Point], point: Point) -> bool {
    let mut inside = false;
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y)
        {
            inside = !inside;
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_inside_and_rejects_outside_and_empty() {
        let square = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        assert!(polygon_contains(&square, Point::new(5.0, 5.0)));
        assert!(!polygon_contains(&square, Point::new(15.0, 5.0)));
        assert!(!polygon_contains(&[], Point::new(0.0, 0.0)));
    }

    #[test]
    fn concave_polygon_respects_even_odd_rule() {
        let shape = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(5.0, 2.0),
            Point::new(0.0, 10.0),
        ];
        assert!(polygon_contains(&shape, Point::new(5.0, 1.0)));
        assert!(!polygon_contains(&shape, Point::new(5.0, 8.0)));
    }
}
