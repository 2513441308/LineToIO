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
}
