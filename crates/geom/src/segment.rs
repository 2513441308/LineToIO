//! 线段与点到线段距离，用于连线命中测试。

use crate::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: Point,
    pub end: Point,
}

impl Segment {
    pub const fn new(start: Point, end: Point) -> Self {
        Segment { start, end }
    }

    /// 点到线段的最短距离。
    pub fn distance_to_point(self, p: Point) -> f64 {
        let dx = self.end.x - self.start.x;
        let dy = self.end.y - self.start.y;
        let len_sq = dx * dx + dy * dy;
        if len_sq <= f64::EPSILON {
            return self.start.distance(p);
        }
        let t = ((p.x - self.start.x) * dx + (p.y - self.start.y) * dy) / len_sq;
        let t = t.clamp(0.0, 1.0);
        let closest = Point::new(self.start.x + t * dx, self.start.y + t * dy);
        closest.distance(p)
    }

    pub fn bounds(self) -> Rect {
        Rect::from_points(self.start, self.end)
    }

    pub fn distance_to_segment(self, other: Self) -> f64 {
        let side = |segment: Self, point: Point| {
            (segment.end.x - segment.start.x) * (point.y - segment.start.y)
                - (segment.end.y - segment.start.y) * (point.x - segment.start.x)
        };
        let straddles = |a, b| (a <= 0.0 && b >= 0.0) || (b <= 0.0 && a >= 0.0);
        if self.bounds().intersects(other.bounds())
            && straddles(side(self, other.start), side(self, other.end))
            && straddles(side(other, self.start), side(other, self.end))
        {
            return 0.0;
        }
        self.distance_to_point(other.start)
            .min(self.distance_to_point(other.end))
            .min(other.distance_to_point(self.start))
            .min(other.distance_to_point(self.end))
    }

    /// 两条线段的交点；平行或不相交返回 None。
    pub fn intersection(self, other: Self) -> Option<Point> {
        let rx = self.end.x - self.start.x;
        let ry = self.end.y - self.start.y;
        let sx = other.end.x - other.start.x;
        let sy = other.end.y - other.start.y;
        let denom = rx * sy - ry * sx;
        if !denom.is_finite() || denom == 0.0 {
            return None;
        }
        let qpx = other.start.x - self.start.x;
        let qpy = other.start.y - self.start.y;
        let t = (qpx * sy - qpy * sx) / denom;
        let u = (qpx * ry - qpy * rx) / denom;
        if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
            return None;
        }
        let point = Point::new(self.start.x + t * rx, self.start.y + t * ry);
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.x - b.x).abs() <= 1e-9 && (a.y - b.y).abs() <= 1e-9
    }

    #[test]
    fn intersection_finds_crossing_and_rejects_disjoint_or_parallel() {
        let a = Segment::new(Point::new(0.0, 0.0), Point::new(10.0, 10.0));
        let b = Segment::new(Point::new(0.0, 10.0), Point::new(10.0, 0.0));
        assert!(
            a.intersection(b)
                .is_some_and(|hit| close(hit, Point::new(5.0, 5.0)))
        );
        let disjoint = Segment::new(Point::new(20.0, 0.0), Point::new(30.0, 10.0));
        assert!(a.intersection(disjoint).is_none());
        let parallel = Segment::new(Point::new(0.0, 1.0), Point::new(10.0, 11.0));
        assert!(a.intersection(parallel).is_none());
        let tiny_a = Segment::new(Point::ORIGIN, Point::new(1e-9, 1e-9));
        let tiny_b = Segment::new(Point::new(0.0, 1e-9), Point::new(1e-9, 0.0));
        assert_eq!(tiny_a.intersection(tiny_b), Some(Point::new(5e-10, 5e-10)));
    }
}
