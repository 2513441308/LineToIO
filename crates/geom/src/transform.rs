//! 二维仿射变换：平移、缩放、旋转与合成，供坐标系换算与几何查询共用。

use crate::{Point, Rect};

/// 二维仿射变换：x' = a·x + c·y + tx，y' = b·x + d·y + ty。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Transform {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub const fn new(a: f64, b: f64, c: f64, d: f64, tx: f64, ty: f64) -> Self {
        Self { a, b, c, d, tx, ty }
    }

    pub const fn translate(dx: f64, dy: f64) -> Self {
        Self::new(1.0, 0.0, 0.0, 1.0, dx, dy)
    }

    pub const fn scale(sx: f64, sy: f64) -> Self {
        Self::new(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    /// 正角从 +x 指向 +y（文档坐标系 y 向下时视觉上为顺时针）。
    pub fn rotate(radians: f64) -> Self {
        let (sin, cos) = radians.sin_cos();
        Self::new(cos, sin, -sin, cos, 0.0, 0.0)
    }

    /// 先应用 `self`，再应用 `next`。
    pub fn then(self, next: Self) -> Self {
        Self {
            a: next.a * self.a + next.c * self.b,
            b: next.b * self.a + next.d * self.b,
            c: next.a * self.c + next.c * self.d,
            d: next.b * self.c + next.d * self.d,
            tx: next.a * self.tx + next.c * self.ty + next.tx,
            ty: next.b * self.tx + next.d * self.ty + next.ty,
        }
    }

    pub fn apply(self, point: Point) -> Point {
        Point::new(
            self.a * point.x + self.c * point.y + self.tx,
            self.b * point.x + self.d * point.y + self.ty,
        )
    }

    /// 变换四个角后的轴对齐包围盒；任一角非有限时返回 `None`。
    pub fn apply_rect(self, rect: Rect) -> Option<Rect> {
        let corners = [
            Point::new(rect.min_x, rect.min_y),
            Point::new(rect.max_x, rect.min_y),
            Point::new(rect.max_x, rect.max_y),
            Point::new(rect.min_x, rect.max_y),
        ];
        let mut bounds: Option<Rect> = None;
        for corner in corners {
            let mapped = self.apply(corner);
            if !mapped.x.is_finite() || !mapped.y.is_finite() {
                return None;
            }
            bounds = Some(match bounds {
                Some(current) => current.union(Rect::from_points(mapped, mapped)),
                None => Rect::from_points(mapped, mapped),
            });
        }
        bounds
    }

    pub fn determinant(self) -> f64 {
        self.a * self.d - self.b * self.c
    }

    pub fn is_finite(self) -> bool {
        [self.a, self.b, self.c, self.d, self.tx, self.ty]
            .iter()
            .all(|v| v.is_finite())
    }

    /// 线性部分退化或不能得到有限的逆变换时返回 `None`。
    pub fn inverse(self) -> Option<Self> {
        if !self.is_finite() {
            return None;
        }
        let x = self.a.abs().max(self.c.abs());
        let y = self.b.abs().max(self.d.abs());
        if x == 0.0 || y == 0.0 {
            return None;
        }
        // 分别归一化两行，避免有效的极大或极小缩放让行列式溢出或下溢。
        let (a, b, c, d) = (self.a / x, self.b / y, self.c / x, self.d / y);
        let det = a * d - b * c;
        if det == 0.0 {
            return None;
        }
        let (a, b, c, d) = ((d / det) / x, (-b / det) / x, (-c / det) / y, (a / det) / y);
        let inverse = Self::new(
            a,
            b,
            c,
            d,
            -(a * self.tx + c * self.ty),
            -(b * self.tx + d * self.ty),
        );
        inverse.is_finite().then_some(inverse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_point(actual: Point, expected: Point) {
        assert!(
            (actual.x - expected.x).abs() <= 1e-9 && (actual.y - expected.y).abs() <= 1e-9,
            "{actual:?} != {expected:?}"
        );
    }

    #[test]
    fn identity_and_basic_transforms_apply_to_points() {
        let point = Point::new(3.0, 4.0);
        assert_eq!(Transform::IDENTITY.apply(point), point);
        assert_eq!(
            Transform::translate(10.0, -2.0).apply(point),
            Point::new(13.0, 2.0)
        );
        assert_eq!(
            Transform::scale(2.0, 0.5).apply(point),
            Point::new(6.0, 2.0)
        );
        assert_point(
            Transform::rotate(std::f64::consts::FRAC_PI_2).apply(point),
            Point::new(-4.0, 3.0),
        );
    }

    #[test]
    fn then_composes_in_application_order() {
        let point = Point::new(1.0, 2.0);
        let combined = Transform::translate(5.0, 0.0).then(Transform::scale(2.0, 2.0));
        assert_eq!(combined.apply(point), Point::new(12.0, 4.0));
        let reversed = Transform::scale(2.0, 2.0).then(Transform::translate(5.0, 0.0));
        assert_eq!(reversed.apply(point), Point::new(7.0, 4.0));
    }

    #[test]
    fn inverse_round_trips_points_and_rejects_degenerate() -> Result<(), &'static str> {
        let transform = Transform::translate(12.0, -7.0)
            .then(Transform::rotate(0.6))
            .then(Transform::scale(1.5, 0.75));
        let inverse = transform.inverse().ok_or("可逆变换")?;
        let point = Point::new(3.5, -1.25);
        assert_point(inverse.apply(transform.apply(point)), point);
        assert!(Transform::scale(0.0, 1.0).inverse().is_none());
        for factor in [1e-180, 1e180] {
            let scaled = Transform::scale(factor, factor);
            let inverse = scaled.inverse().ok_or("非零缩放有有限逆变换")?;
            assert_point(inverse.apply(scaled.apply(point)), point);
        }
        assert!(
            Transform::new(f64::NAN, 0.0, 0.0, 1.0, 0.0, 0.0)
                .inverse()
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn fixed_seed_affine_inverse_preserves_points() -> Result<(), &'static str> {
        let mut seed = 170018_u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 16) / 65_535.0
        };
        for _ in 0..256 {
            let point = Point::new(sample() * 200. - 100., sample() * 200. - 100.);
            let transform = Transform::rotate(sample() * std::f64::consts::TAU)
                .then(Transform::scale(sample() + 0.25, -sample() - 0.25))
                .then(Transform::translate(
                    sample() * 200. - 100.,
                    sample() * 200. - 100.,
                ));
            let inverse = transform.inverse().ok_or("nonzero scales are invertible")?;
            assert_point(inverse.apply(transform.apply(point)), point);
            assert_point(transform.apply(inverse.apply(point)), point);
        }
        Ok(())
    }

    #[test]
    fn apply_rect_returns_axis_aligned_bounds_or_none() -> Result<(), &'static str> {
        let rect = Rect::new(0.0, 0.0, 10.0, 4.0);
        let rotated = Transform::rotate(std::f64::consts::FRAC_PI_2)
            .apply_rect(rect)
            .ok_or("有限")?;
        assert!(
            (rotated.min_x - -4.0).abs() <= 1e-9
                && (rotated.max_x - 0.0).abs() <= 1e-9
                && (rotated.min_y - 0.0).abs() <= 1e-9
                && (rotated.max_y - 10.0).abs() <= 1e-9
        );
        assert!(
            Transform::new(f64::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0)
                .apply_rect(rect)
                .is_none()
        );
        Ok(())
    }
}
