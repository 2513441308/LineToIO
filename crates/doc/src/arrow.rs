//! 文档坐标端点解析，正式显示、预览、命中与边界唯一来源。
use crate::{ArrowEndpoint, ElementId, ElementKind, ElementStore, ShapeKind};
use lineto_geom::{Point, Rect};

/// 判定源中心到目标端点的方向是否足够明确，避免零向量参与平均。
const SHARED_DIRECTION_EPSILON: f64 = 1e-9;
/// 平均方向接近零表示各目标几乎完全相反，退回确定性固定方向。
const SHARED_AVERAGE_EPSILON: f64 = 1e-6;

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

    /// 当前路线起点是否属于已登记的共享起点组。
    ///
    /// 已知箭头身份时只按该箭头的成员登记判断，避免端点相同的普通 Fixed 箭头被误判。
    /// 无 ID 的旧查询才按端点对匹配，同时匹配终点以区分拆分后起点相同的箭头。
    pub(crate) fn route_start_is_shared(
        &self,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        arrow_id: Option<ElementId>,
    ) -> bool {
        if !matches!(start, ArrowEndpoint::Fixed { .. }) {
            return false;
        }
        if let Some(id) = arrow_id {
            return self.arrow_start_is_shared(id)
                && matches!(
                    self.get(id).map(|element| &element.kind),
                    Some(ElementKind::Arrow {
                        start: stored_start,
                        ..
                    }) if *stored_start == start
                );
        }
        self.iter().any(|element| {
            self.arrow_start_is_shared(element.id)
                && matches!(
                    &element.kind,
                    ElementKind::Arrow {
                        start: candidate_start,
                        end: candidate_end,
                        ..
                    } if *candidate_start == start && *candidate_end == end
                )
        })
    }

    /// 共享组内箭头另一端当前可见落点：自由点、绑定轮廓点或固定轮廓点。
    fn visible_other_endpoint(
        &self,
        endpoint: ArrowEndpoint,
        source_center: Point,
    ) -> Option<Point> {
        let point = match endpoint {
            ArrowEndpoint::Free(point) => point,
            ArrowEndpoint::Bound(id) => {
                let (kind, bounds, radius) = self.anchor_shape(id)?;
                crate::boundary_point(kind, bounds, radius, source_center)
            }
            ArrowEndpoint::Fixed { target, direction } => {
                self.fixed_endpoint_point(target, direction)?
            }
        };
        (point.x.is_finite() && point.y.is_finite()).then_some(point)
    }

    fn project_world_direction(
        kind: ShapeKind,
        bounds: Rect,
        radius: f64,
        center: Point,
        direction: Point,
    ) -> Option<Point> {
        let length = direction.x.hypot(direction.y);
        if !direction.x.is_finite()
            || !direction.y.is_finite()
            || !length.is_finite()
            || length <= SHARED_DIRECTION_EPSILON
        {
            return None;
        }
        let ux = direction.x / length;
        let uy = direction.y / length;
        let extent = bounds.width().max(bounds.height()).max(1.0);
        let towards = Point::new(center.x + ux * extent, center.y + uy * extent);
        if !towards.x.is_finite() || !towards.y.is_finite() || towards == center {
            return None;
        }
        let point = crate::boundary_point(kind, bounds, radius, towards);
        (point.x.is_finite() && point.y.is_finite() && point != center).then_some(point)
    }

    /// 共享起点按当前源形状与组内各箭头另一端位置动态求平均方向并投影到轮廓。
    ///
    /// 退化情况优先退回保存的固定方向，必要时再用首个有效单位方向。
    fn shared_start_point(&self, endpoint: ArrowEndpoint) -> Option<Point> {
        let ArrowEndpoint::Fixed { target, direction } = endpoint else {
            return None;
        };
        let (kind, bounds, radius) = self.anchor_shape(target)?;
        let center = bounds.center();
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut first_valid = None;
        for id in self.arrows_bound_to(target) {
            let Some(element) = self.get(id).filter(|_| self.arrow_start_is_shared(id)) else {
                continue;
            };
            let ElementKind::Arrow { start, end, .. } = &element.kind else {
                continue;
            };
            if *start != endpoint {
                continue;
            }
            let Some(other) = self.visible_other_endpoint(*end, center) else {
                continue;
            };
            let dx = other.x - center.x;
            let dy = other.y - center.y;
            let length = dx.hypot(dy);
            if !length.is_finite() || length <= SHARED_DIRECTION_EPSILON {
                continue;
            }
            let ux = dx / length;
            let uy = dy / length;
            if !ux.is_finite() || !uy.is_finite() {
                continue;
            }
            sum_x += ux;
            sum_y += uy;
            if first_valid.is_none() {
                first_valid = Some(Point::new(ux, uy));
            }
        }
        let average = || {
            let length = sum_x.hypot(sum_y);
            if !length.is_finite() || length <= SHARED_AVERAGE_EPSILON {
                return None;
            }
            Self::project_world_direction(
                kind,
                bounds,
                radius,
                center,
                Point::new(sum_x / length, sum_y / length),
            )
        };
        average()
            .or_else(|| self.fixed_endpoint_point(target, direction))
            .or_else(|| {
                first_valid.and_then(|first| {
                    Self::project_world_direction(kind, bounds, radius, center, first)
                })
            })
    }

    pub fn arrow_points(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> Option<(Point, Point)> {
        self.arrow_points_impl(start, end, None)
    }

    /// 按箭头 ElementId 解析端点；共享起点身份只由该箭头登记决定。
    pub fn arrow_points_for(
        &self,
        arrow_id: ElementId,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
    ) -> Option<(Point, Point)> {
        self.arrow_points_impl(start, end, Some(arrow_id))
    }

    pub(crate) fn arrow_points_impl(
        &self,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        arrow_id: Option<ElementId>,
    ) -> Option<(Point, Point)> {
        let a = self.endpoint_position(start)?;
        let b = self.endpoint_position(end)?;
        let shared_start = self.route_start_is_shared(start, end, arrow_id);
        let boundary =
            |endpoint: ArrowEndpoint, towards: Point, force_shared: bool| -> Option<Point> {
                match endpoint {
                    ArrowEndpoint::Free(p) => Some(p),
                    ArrowEndpoint::Fixed { target, direction } => {
                        if force_shared {
                            self.shared_start_point(endpoint)
                        } else {
                            self.fixed_endpoint_point(target, direction)
                        }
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
        let p = boundary(start, b, shared_start)?;
        let q = boundary(end, a, false)?;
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
                    || self.shared_start_point(endpoint).is_some()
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
