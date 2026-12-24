//! 线段与点到线段距离，用于连线命中测试。

use crate::{Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub start: Point,
    pub end: Point,
}

/// Finite segments can intersect at a point or share a segment in the receiver's direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SegmentIntersection {
    Disjoint,
    Point(Point),
    Overlap(Segment),
}

pub(crate) fn finite(point: Point) -> bool {
    point.x.is_finite() && point.y.is_finite()
}

pub(crate) fn clip_valid(rect: Rect) -> bool {
    finite(Point::new(rect.min_x, rect.min_y))
        && finite(Point::new(rect.max_x, rect.max_y))
        && rect.min_x <= rect.max_x
        && rect.min_y <= rect.max_y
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

    /// Closed-segment intersection. Returns `None` for nonfinite input or arithmetic overflow.
    pub fn relation(self, other: Self) -> Option<SegmentIntersection> {
        use SegmentIntersection::{Disjoint, Overlap};
        let (a, b, c, d) = (self.start, self.end, other.start, other.end);
        if ![a, b, c, d].into_iter().all(finite) {
            return None;
        }
        if !self.bounds().intersects(other.bounds()) {
            return Some(Disjoint);
        }
        let r = Point::new(b.x - a.x, b.y - a.y);
        let s = Point::new(d.x - c.x, d.y - c.y);
        let q = Point::new(c.x - a.x, c.y - a.y);
        if ![r, s, q].into_iter().all(finite) {
            return None;
        }
        let sx = r.x.abs().max(s.x.abs()).max(q.x.abs());
        let sy = r.y.abs().max(s.y.abs()).max(q.y.abs());
        let scale = |p: Point| {
            Point::new(
                if sx == 0.0 { 0.0 } else { p.x / sx },
                if sy == 0.0 { 0.0 } else { p.y / sy },
            )
        };
        let (u, v, w) = (scale(r), scale(s), scale(q));
        let cross = |x: Point, y: Point| x.x * y.y - x.y * y.x;
        let det = cross(u, v);
        if det != 0.0 {
            let t = cross(w, v) / det;
            let k = cross(w, u) / det;
            if !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&k) {
                return Some(Disjoint);
            }
            let p = if t == 0.0 {
                a
            } else if t == 1.0 {
                b
            } else {
                Point::new(a.x + t * r.x, a.y + t * r.y)
            };
            return finite(p).then_some(SegmentIntersection::Point(p));
        }
        if cross(w, u) != 0.0 || cross(w, v) != 0.0 {
            return Some(Disjoint);
        }
        let x_axis = r.x.abs().max(s.x.abs()) >= r.y.abs().max(s.y.abs());
        let key = |p: Point| if x_axis { p.x } else { p.y };
        let order = |a, b| if key(a) <= key(b) { (a, b) } else { (b, a) };
        let (lo1, hi1) = order(a, b);
        let (lo2, hi2) = order(c, d);
        let lo = if key(lo1) >= key(lo2) { lo1 } else { lo2 };
        let hi = if key(hi1) <= key(hi2) { hi1 } else { hi2 };
        if key(lo) > key(hi) {
            Some(Disjoint)
        } else if key(lo) == key(hi) {
            Some(SegmentIntersection::Point(lo))
        } else if key(a) <= key(b) {
            Some(Overlap(Self::new(lo, hi)))
        } else {
            Some(Overlap(Self::new(hi, lo)))
        }
    }

    /// Clips the centerline to an inclusive rectangle, keeping the original direction.
    pub fn clip_to_rect(self, rect: Rect) -> Option<Self> {
        self.checked_clip(rect).ok().flatten()
    }

    pub(crate) fn checked_clip(self, rect: Rect) -> Result<Option<Self>, ()> {
        if !clip_valid(rect) || !finite(self.start) || !finite(self.end) {
            return Err(());
        }
        let out = |p: Point| {
            u8::from(p.x < rect.min_x)
                | (u8::from(p.x > rect.max_x) << 1)
                | (u8::from(p.y < rect.min_y) << 2)
                | (u8::from(p.y > rect.max_y) << 3)
        };
        let (mut a, mut b) = (self.start, self.end);
        for _ in 0..=8 {
            let (x, y) = (out(a), out(b));
            if (x | y) == 0 {
                return Ok(Some(Self::new(a, b)));
            }
            if (x & y) != 0 {
                return Ok(None);
            }
            let (p, q, code) = if x != 0 { (a, b, x) } else { (b, a, y) };
            let (dx, dy) = (q.x - p.x, q.y - p.y);
            if !dx.is_finite() || !dy.is_finite() {
                return Err(());
            }
            let clipped = if code & 3 != 0 {
                let edge = if code & 1 != 0 {
                    rect.min_x
                } else {
                    rect.max_x
                };
                Point::new(edge, p.y + ((edge - p.x) / dx) * dy)
            } else {
                let edge = if code & 4 != 0 {
                    rect.min_y
                } else {
                    rect.max_y
                };
                Point::new(p.x + ((edge - p.y) / dy) * dx, edge)
            };
            if !finite(clipped) {
                return Err(());
            }
            if x != 0 {
                a = clipped;
            } else {
                b = clipped;
            }
        }
        Err(())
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
    fn relation_distinguishes_overlap_touch_points_and_disjoint() {
        use SegmentIntersection::{Disjoint, Overlap};
        let line = |a, b| Segment::new(Point::new(a, 0.0), Point::new(b, 0.0));
        assert_eq!(
            line(10.0, 0.0).relation(line(4.0, 12.0)),
            Some(Overlap(line(10.0, 4.0)))
        );
        assert_eq!(
            line(0.0, 10.0).relation(line(10.0, 12.0)),
            Some(SegmentIntersection::Point(Point::new(10.0, 0.0)))
        );
        assert_eq!(
            line(0.0, 10.0).relation(line(4.0, 4.0)),
            Some(SegmentIntersection::Point(Point::new(4.0, 0.0)))
        );
        assert_eq!(line(0.0, 1.0).relation(line(2.0, 4.0)), Some(Disjoint));
        assert_eq!(line(f64::NAN, 0.0).relation(line(0.0, 1.0)), None);
        for size in [1e-200, 1e200] {
            let a = Segment::new(Point::ORIGIN, Point::new(size, size));
            let b = Segment::new(Point::new(0.0, size), Point::new(size, 0.0));
            assert_eq!(
                a.relation(b),
                Some(SegmentIntersection::Point(Point::new(
                    size / 2.0,
                    size / 2.0
                )))
            );
        }
    }

    #[test]
    fn clipping_keeps_direction_and_boundary_touches() {
        let clip = Rect::new(0.0, 0.0, 10.0, 10.0);
        let line = Segment::new(Point::new(12.0, 5.0), Point::new(-2.0, 5.0));
        assert_eq!(
            line.clip_to_rect(clip),
            Some(Segment::new(Point::new(10.0, 5.0), Point::new(0.0, 5.0)))
        );
        let touching = Segment::new(Point::new(-2.0, 2.0), Point::ORIGIN);
        assert_eq!(
            touching.clip_to_rect(clip),
            Some(Segment::new(Point::ORIGIN, Point::ORIGIN))
        );
        assert!(line.clip_to_rect(Rect::new(0.0, 6.0, 10.0, 10.0)).is_none());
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
