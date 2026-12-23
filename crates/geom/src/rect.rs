//! 轴对齐矩形，用于元素包围盒与命中测试。

use crate::Point;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl Rect {
    pub const fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Self {
        Rect {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        Rect {
            min_x: a.x.min(b.x),
            min_y: a.y.min(b.y),
            max_x: a.x.max(b.x),
            max_y: a.y.max(b.y),
        }
    }

    pub fn width(self) -> f64 {
        self.max_x - self.min_x
    }

    pub fn height(self) -> f64 {
        self.max_y - self.min_y
    }

    pub fn center(self) -> Point {
        Point::new(
            (self.min_x + self.max_x) / 2.0,
            (self.min_y + self.max_y) / 2.0,
        )
    }

    pub fn contains(self, p: Point) -> bool {
        p.x >= self.min_x && p.x <= self.max_x && p.y >= self.min_y && p.y <= self.max_y
    }

    pub fn contains_rect(self, other: Rect) -> bool {
        self.contains(Point::new(other.min_x, other.min_y))
            && self.contains(Point::new(other.max_x, other.max_y))
    }

    pub fn intersection(self, other: Rect) -> Option<Rect> {
        self.intersects(other).then(|| {
            Self::new(
                self.min_x.max(other.min_x),
                self.min_y.max(other.min_y),
                self.max_x.min(other.max_x),
                self.max_y.min(other.max_y),
            )
        })
    }

    pub fn union(self, other: Rect) -> Rect {
        Rect {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
        }
    }

    /// 移动指定边（-1/0/1 为左/不动/右或上/不动/下），对边固定且不翻转。
    pub fn resized(self, handle: (i8, i8), dx: f64, dy: f64, minimum: f64) -> Self {
        if !dx.is_finite() || !dy.is_finite() || !minimum.is_finite() || minimum <= 0.0 {
            return self;
        }
        let mut r = self;
        match handle.0 {
            -1 => r.min_x = (self.min_x + dx).min(self.max_x - minimum),
            1 => r.max_x = (self.max_x + dx).max(self.min_x + minimum),
            _ => {}
        }
        match handle.1 {
            -1 => r.min_y = (self.min_y + dy).min(self.max_y - minimum),
            1 => r.max_y = (self.max_y + dy).max(self.min_y + minimum),
            _ => {}
        }
        if [r.min_x, r.min_y, r.max_x, r.max_y]
            .iter()
            .all(|v| v.is_finite())
        {
            r
        } else {
            self
        }
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.min_x <= other.max_x
            && other.min_x <= self.max_x
            && self.min_y <= other.max_y
            && other.min_y <= self.max_y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_handles_fix_opposite_edges_and_clamp_without_flipping() {
        let r = Rect::new(100.0, 100.0, 240.0, 200.0);
        for (h, expected) in [
            ((-1, -1), Rect::new(80.0, 90.0, 240.0, 200.0)),
            ((0, -1), Rect::new(100.0, 90.0, 240.0, 200.0)),
            ((1, -1), Rect::new(100.0, 90.0, 220.0, 200.0)),
            ((1, 0), Rect::new(100.0, 100.0, 220.0, 200.0)),
            ((1, 1), Rect::new(100.0, 100.0, 220.0, 190.0)),
            ((0, 1), Rect::new(100.0, 100.0, 240.0, 190.0)),
            ((-1, 1), Rect::new(80.0, 100.0, 240.0, 190.0)),
            ((-1, 0), Rect::new(80.0, 100.0, 240.0, 200.0)),
        ] {
            assert_eq!(r.resized(h, -20.0, -10.0, 32.0), expected);
        }
        assert_eq!(
            r.resized((-1, -1), 1000.0, 1000.0, 32.0),
            Rect::new(208.0, 168.0, 240.0, 200.0)
        );
        assert_eq!(
            r.resized((1, 1), -1000.0, -1000.0, 32.0),
            Rect::new(100.0, 100.0, 132.0, 132.0)
        );
        assert_eq!(r.resized((1, 1), f64::NAN, 5.0, 32.0), r);
    }
}
