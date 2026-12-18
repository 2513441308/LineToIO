//! 文档坐标端点解析，正式显示、预览、命中与边界唯一来源。
use crate::{ArrowEndpoint, ElementKind, ElementStore};
use lineto_geom::Point;
impl ElementStore {
    pub fn endpoint_position(&self, endpoint: ArrowEndpoint) -> Option<Point> {
        let p = match endpoint {
            ArrowEndpoint::Free(p) => p,
            ArrowEndpoint::Bound(id) => {
                let ElementKind::Shape { bounds, .. } = &self.get(id)?.kind else {
                    return None;
                };
                bounds.center()
            }
        };
        (p.x.is_finite() && p.y.is_finite()).then_some(p)
    }
    pub fn arrow_points(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> Option<(Point, Point)> {
        let a = self.endpoint_position(start)?;
        let b = self.endpoint_position(end)?;
        let boundary = |endpoint: ArrowEndpoint, towards| -> Option<Point> {
            match endpoint {
                ArrowEndpoint::Free(p) => Some(p),
                ArrowEndpoint::Bound(id) => {
                    let e = self.get(id)?;
                    let ElementKind::Shape { kind, bounds, .. } = &e.kind else {
                        return None;
                    };
                    Some(crate::boundary_point(
                        *kind,
                        *bounds,
                        f64::from(e.style.corner_radius),
                        towards,
                    ))
                }
            }
        };
        let p = boundary(start, b)?;
        let q = boundary(end, a)?;
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = dx.hypot(dy);
        if !len.is_finite() || ![p.x, p.y, q.x, q.y].into_iter().all(f64::is_finite) {
            return None;
        }
        if len <= 1e-9 || (q.x - p.x) * (dx / len) + (q.y - p.y) * (dy / len) <= 1e-9 {
            let middle = Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5);
            Some((middle, middle))
        } else {
            Some((p, q))
        }
    }
    pub fn valid_arrow(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> bool {
        if start.binding().is_some() && start.binding() == end.binding() {
            return false;
        }
        self.arrow_points(start, end).is_some_and(|(a, b)| {
            let length = (a.x - b.x).hypot(a.y - b.y);
            length.is_finite() && length > 1e-6
        })
    }
}
