//! 文档坐标端点解析，正式显示、预览、命中与边界唯一来源。
use crate::{ArrowEndpoint, ElementId, ElementKind, ElementStore, ShapeKind};
use lineto_geom::{Point, Rect};
impl ElementStore {
    /// 记录形状局部方向，之后只随该形状的几何变化。
    pub fn fixed_endpoint_at(&self, target: ElementId, point: Point) -> Option<ArrowEndpoint> {
        let (_, bounds, _) = self.anchor_shape(target)?;
        let center = bounds.center();
        let x = (point.x - center.x) / (bounds.width() * 0.5);
        let y = (point.y - center.y) / (bounds.height() * 0.5);
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let scale = x.abs().max(y.abs());
        let direction = if scale == 0.0 {
            Point::new(1.0, 0.0)
        } else {
            Point::new(x / scale, y / scale)
        };
        self.fixed_endpoint_point(target, direction)?;
        Some(ArrowEndpoint::Fixed { target, direction })
    }

    pub fn fixed_endpoint_point(&self, target: ElementId, direction: Point) -> Option<Point> {
        let (kind, bounds, radius) = self.anchor_shape(target)?;
        let scale = direction.x.abs().max(direction.y.abs());
        if !direction.x.is_finite() || !direction.y.is_finite() || scale == 0.0 || scale > 1.0 {
            return None;
        }
        let center = bounds.center();
        let towards = Point::new(
            center.x + direction.x / scale * (bounds.width() * 0.5),
            center.y + direction.y / scale * (bounds.height() * 0.5),
        );
        if !towards.x.is_finite() || !towards.y.is_finite() || towards == center {
            return None;
        }
        let point = crate::boundary_point(kind, bounds, radius, towards);
        (point.x.is_finite() && point.y.is_finite() && point != center).then_some(point)
    }

    pub(crate) fn anchor_shape(&self, target: ElementId) -> Option<(ShapeKind, Rect, f64)> {
        let element = self.get(target)?;
        let ElementKind::Shape { kind, bounds, .. } = element.kind else {
            return None;
        };
        let radius = f64::from(element.style.corner_radius);
        (bounds.width().is_finite()
            && bounds.height().is_finite()
            && bounds.width() > 0.0
            && bounds.height() > 0.0
            && radius.is_finite())
        .then_some((kind, bounds, radius))
    }

    /// 解析自动绑定方向时，另一端若已绑定，继续使用其目标图形中心。
    pub fn endpoint_position(&self, endpoint: ArrowEndpoint) -> Option<Point> {
        let p = match endpoint {
            ArrowEndpoint::Free(p) => p,
            ArrowEndpoint::Bound(id) | ArrowEndpoint::Fixed { target: id, .. } => {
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
                ArrowEndpoint::Fixed { target, direction } => {
                    self.fixed_endpoint_point(target, direction)
                }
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
        // 固定点不可被自动布局的方向限制替换成中点。
        if matches!(start, ArrowEndpoint::Fixed { .. })
            || matches!(end, ArrowEndpoint::Fixed { .. })
        {
            return Some((p, q));
        }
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
    /// 检查端点本身及其引用，不依赖另一端的位置或路线是否可见。
    pub fn valid_arrow_endpoint(&self, endpoint: ArrowEndpoint) -> bool {
        match endpoint {
            ArrowEndpoint::Free(_) => self.endpoint_position(endpoint).is_some(),
            ArrowEndpoint::Bound(target) => self.anchor_shape(target).is_some(),
            ArrowEndpoint::Fixed { target, direction } => {
                self.fixed_endpoint_point(target, direction).is_some()
            }
        }
    }

    /// 文档可以保留暂时没有路线的连接，例如两个目标形状重叠。
    pub fn valid_arrow_structure(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> bool {
        self.valid_arrow_endpoint(start)
            && self.valid_arrow_endpoint(end)
            && !(start.binding().is_some() && start.binding() == end.binding())
            && match (start, end) {
                (ArrowEndpoint::Free(a), ArrowEndpoint::Free(b)) => visible_length(a, b),
                _ => true,
            }
    }

    /// 创建和端点编辑要求当前有可绘制的路线。
    pub fn valid_arrow(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> bool {
        self.arrow_route(start, end).is_some()
    }
}

pub(crate) fn visible_length(a: Point, b: Point) -> bool {
    let length = (a.x - b.x).hypot(a.y - b.y);
    length.is_finite() && length > 1e-6
}
