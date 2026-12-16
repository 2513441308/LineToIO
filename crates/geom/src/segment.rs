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
}
