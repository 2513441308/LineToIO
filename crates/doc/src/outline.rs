//! 从形状中心射向目标的真实轮廓交点，纯文档坐标。
use crate::ShapeKind;
use lineto_geom::{Point, Rect};

pub fn boundary_point(kind: ShapeKind, bounds: Rect, corner_radius: f64, towards: Point) -> Point {
    let c = bounds.center();
    if ![c.x, c.y, bounds.width(), bounds.height()]
        .iter()
        .all(|v| v.is_finite())
    {
        return Point::ORIGIN;
    }
    let (hx, hy) = (bounds.width() / 2.0, bounds.height() / 2.0);
    if hx <= 0.0 || hy <= 0.0 {
        return c;
    }
    let (mut dx, mut dy) = (towards.x - c.x, towards.y - c.y);
    if !dx.is_finite() || !dy.is_finite() || dx.hypot(dy) < 1e-9 {
        (dx, dy) = (1.0, 0.0);
    }
    let scale = dx.abs().max(dy.abs());
    dx /= scale;
    dy /= scale;
    let (x, y) = (dx.abs(), dy.abs());
    let t = match kind {
        ShapeKind::Circle | ShapeKind::Ellipse => {
            1.0 / ((x / hx).powi(2) + (y / hy).powi(2)).sqrt()
        }
        ShapeKind::Diamond => 1.0 / (x / hx + y / hy),
        _ => {
            let t = (hx / x).min(hy / y);
            let radius = match kind {
                ShapeKind::RoundedRect => corner_radius.max(0.0).min(hx).min(hy),
                ShapeKind::Terminator => hx.min(hy),
                _ => 0.0,
            };
            if radius == 0.0 || x * t <= hx - radius || y * t <= hy - radius {
                t
            } else {
                let (cx, cy) = (hx - radius, hy - radius);
                let dot = x * cx + y * cy;
                let length = x * x + y * y;
                (dot + (dot * dot - length * (cx * cx + cy * cy - radius * radius))
                    .max(0.0)
                    .sqrt())
                    / length
            }
        }
    };
    Point::new(c.x + dx * t, c.y + dy * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_shape_intersects_its_actual_outline_in_all_directions() {
        let b = Rect::new(100.0, 200.0, 260.0, 300.0);
        let c = b.center();
        for kind in [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Diamond,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Terminator,
        ] {
            for (dx, dy) in [
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.0, 1.0),
                (0.0, -1.0),
                (1.0, 1.0),
                (-1.0, -1.0),
                (1.6, 1.0),
                (-1.6, 1.0),
            ] {
                let p = boundary_point(
                    kind,
                    b,
                    12.0,
                    Point::new(c.x + dx * 200.0, c.y + dy * 200.0),
                );
                let (x, y) = ((p.x - c.x).abs(), (p.y - c.y).abs());
                let v = match kind {
                    ShapeKind::Circle | ShapeKind::Ellipse => {
                        (x / 80.0).powi(2) + (y / 50.0).powi(2) - 1.0
                    }
                    ShapeKind::Diamond => x / 80.0 + y / 50.0 - 1.0,
                    ShapeKind::Rect => (x - 80.0).max(y - 50.0),
                    _ => {
                        let r = if kind == ShapeKind::Terminator {
                            50.0
                        } else {
                            12.0
                        };
                        let (qx, qy) = (x - (80.0 - r), y - (50.0 - r));
                        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
                    }
                };
                assert!(v.abs() < 1e-7, "{kind:?}: {p:?} residual {v}");
                assert!(((p.x - c.x) * dy - (p.y - c.y) * dx).abs() < 1e-7);
            }
            assert_eq!(boundary_point(kind, b, 12.0, c), Point::new(260.0, 250.0));
        }
    }
}
