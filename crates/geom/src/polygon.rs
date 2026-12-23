//! 多边形点包含判断。

use crate::Point;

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
